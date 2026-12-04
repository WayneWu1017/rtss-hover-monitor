//! hover-monitor-service: Windows service host for the PawnIO telemetry loop.

#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::sync::Arc;

#[cfg(windows)]
fn build_reply_from(
    sample: Option<&pawnio_core::CpuTelemetrySample>,
    driver_ready: bool,
) -> pawnio_core::PawnIoWireReply {
    match sample {
        Some(sample) => pawnio_core::PawnIoWireReply::from_sample(sample, driver_ready),
        // No sample available: still answer with a well-formed frame so the
        // client can tell "driver not ready" apart from a transport failure.
        None => pawnio_core::PawnIoWireReply::from_sample(
            &pawnio_core::CpuTelemetrySample::default(),
            driver_ready,
        ),
    }
}

#[cfg(windows)]
fn build_reply(engine: &mut pawnio_core::PawnIoEngine) -> pawnio_core::PawnIoWireReply {
    let sample = engine.read_sample();
    build_reply_from(sample.as_ref(), engine.is_driver_ready())
}

#[cfg(windows)]
const SERVICE_NAME: &str = "HoverMonitorService";

#[cfg(windows)]
windows_service::define_windows_service!(ffi_service_main, service_main);

#[cfg(windows)]
fn service_main(_arguments: Vec<std::ffi::OsString>) {
    let _ = run_service();
}

/// Drives the service lifetime: report Running, serve telemetry over the
/// named pipe until Stop/Shutdown arrives, then report Stopped.
#[cfg(windows)]
fn run_service() -> windows_service::Result<()> {
    use windows_service::service::{
        ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::service::ServiceControl;

    let shutdown = Arc::new(AtomicBool::new(false));

    let handler_shutdown = Arc::clone(&shutdown);
    let status_handle = service_control_handler::register(SERVICE_NAME, move |control| {
        match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                handler_shutdown.store(true, Ordering::Release);
                // Unblock the pending ConnectNamedPipe so we exit immediately.
                pawnio_core::pipe::wake_pipe_for_shutdown();
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    })?;

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        exit_code: ServiceExitCode::Win32(0),
        process_id: None,
        checkpoint: 0,
        wait_hint: std::time::Duration::default(),
    })?;

    serve_loop(&shutdown);

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        process_id: None,
        checkpoint: 0,
        wait_hint: std::time::Duration::default(),
    })?;

    Ok(())
}

/// Creates the telemetry pipe server and answers one client at a time until
/// `shutdown` is set. A pipe-creation failure is logged and the loop exits
/// cleanly rather than taking the whole service down.
#[cfg(windows)]
fn serve_loop(shutdown: &Arc<AtomicBool>) {
    let server = match pawnio_core::pipe::PipeServer::create() {
        Ok(server) => server,
        Err(err) => {
            eprintln!("hover-monitor-service: pipe server creation failed: {err}");
            return;
        }
    };

    let mut engine = pawnio_core::PawnIoEngine::new();
    while !shutdown.load(Ordering::Acquire) {
        if let Err(err) = server.serve_once(|| build_reply(&mut engine)) {
            eprintln!("hover-monitor-service: pipe serve error: {err}");
        }
    }
}

#[cfg(windows)]
fn main() {
    if std::env::args().any(|arg| arg == "--console") {
        // Local debugging without the SCM: run the pipe loop directly.
        serve_loop(&Arc::new(AtomicBool::new(false)));
        return;
    }

    if let Err(err) = windows_service::service_dispatcher::start(SERVICE_NAME, ffi_service_main) {
        eprintln!("hover-monitor-service: service dispatcher start failed: {err}");
    }
}

#[cfg(not(windows))]
fn main() {}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use pawnio_core::protocol::FLAG_DRIVER_READY;
    use pawnio_core::{CpuTelemetrySample, PawnIoEngine, PawnIoWireReply};

    #[test]
    fn test_service_reply_builder_without_driver() {
        // No sample + driver not ready => no data may be surfaced.
        let reply = build_reply_from(None, false);
        let bytes = reply.encode();
        let decoded = PawnIoWireReply::decode(&bytes).expect("encode/decode round-trip");
        assert_eq!(decoded.flags & FLAG_DRIVER_READY, 0);
        assert!(decoded.into_sample().is_none());

        // Engine-driven reply must always be a valid frame; when the driver is
        // not ready the FLAG_DRIVER_READY bit must stay clear.
        let mut engine = PawnIoEngine::new();
        let reply = build_reply(&mut engine);
        assert!(PawnIoWireReply::decode(&reply.encode()).is_some());
        if !engine.is_driver_ready() {
            assert_eq!(reply.flags & FLAG_DRIVER_READY, 0);
        }

        // A real sample with a ready driver round-trips exactly.
        let sample = CpuTelemetrySample {
            cpu_temp_c: Some(62.5),
            cpu_power_w: Some(48.2),
            cpu_clock_mhz: Some(5150.0),
            vendor: pawnio_core::CpuVendor::Intel,
        };
        let reply = build_reply_from(Some(&sample), true);
        assert_eq!(PawnIoWireReply::decode(&reply.encode()).expect("valid frame").into_sample(), Some(sample));
    }
}

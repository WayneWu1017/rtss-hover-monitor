; NSIS installer hooks for Hover Monitor (Tauri v2 NSIS bundle).
; Manages the HoverMonitorService Windows service and offers an optional
; silent PawnIO kernel driver install for CPU temperature / package power.

; Stops and deletes HoverMonitorService, then waits (up to 20 * 250 ms) until
; the SCM reports the service is fully gone, so a quick reinstall/uninstall
; does not race with a pending delete.
!macro HM_STOP_AND_DELETE_SERVICE
  !ifdef HM_SVC_BASE
    !undef HM_SVC_BASE
  !endif
  !define HM_SVC_BASE ${__LINE__}

  nsExec::ExecToLog '"$SYSDIR\sc.exe" stop HoverMonitorService'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\sc.exe" delete HoverMonitorService'
  Pop $0

  StrCpy $1 0
hm_svc_wait_${HM_SVC_BASE}:
  nsExec::Exec '"$SYSDIR\sc.exe" query HoverMonitorService'
  Pop $0
  ; Non-zero exit code from sc.exe query: the service is gone, we are done.
  IntCmp $0 0 0 hm_svc_done_${HM_SVC_BASE} hm_svc_done_${HM_SVC_BASE}
  Sleep 250
  IntOp $1 $1 + 1
  IntCmp $1 20 hm_svc_done_${HM_SVC_BASE} hm_svc_wait_${HM_SVC_BASE} hm_svc_done_${HM_SVC_BASE}
hm_svc_done_${HM_SVC_BASE}:

  !undef HM_SVC_BASE
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro HM_STOP_AND_DELETE_SERVICE
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !ifdef HM_POSTINSTALL_BASE
    !undef HM_POSTINSTALL_BASE
  !endif
  !define HM_POSTINSTALL_BASE ${__LINE__}

  ; If PawnIO is already installed, skip the prompt and register directly.
  IfFileExists "C:\Program Files\PawnIO\PawnIOLib.dll" register_service_${HM_POSTINSTALL_BASE} check_cpu_${HM_POSTINSTALL_BASE}

check_cpu_${HM_POSTINSTALL_BASE}:
  ReadRegStr $0 HKLM "HARDWARE\DESCRIPTION\System\CentralProcessor\0" "VendorIdentifier"
  StrCmp $0 "AuthenticAMD" prompt_pawnio_${HM_POSTINSTALL_BASE} 0
  StrCmp $0 "GenuineIntel" prompt_pawnio_${HM_POSTINSTALL_BASE} skip_pawnio_${HM_POSTINSTALL_BASE}

prompt_pawnio_${HM_POSTINSTALL_BASE}:
  IfSilent 0 show_pawnio_prompt_${HM_POSTINSTALL_BASE}
  Goto skip_pawnio_${HM_POSTINSTALL_BASE}

show_pawnio_prompt_${HM_POSTINSTALL_BASE}:
  MessageBox MB_YESNO|MB_ICONQUESTION "Install PawnIO kernel driver to enable CPU temperature and package power monitoring? (Skip if you use strict anti-cheat such as FACEIT)" IDNO skip_pawnio_${HM_POSTINSTALL_BASE}
  nsExec::ExecToLog '"$INSTDIR\redist\PawnIO_setup.exe" -install -silent'
  Pop $0

skip_pawnio_${HM_POSTINSTALL_BASE}:
  ; Fall through to register_service: it re-checks PawnIOLib.dll and skips
  ; service registration when PawnIO was declined or is not present.

register_service_${HM_POSTINSTALL_BASE}:
  IfFileExists "C:\Program Files\PawnIO\PawnIOLib.dll" 0 skip_service_${HM_POSTINSTALL_BASE}
  nsExec::ExecToLog '"$SYSDIR\sc.exe" create HoverMonitorService binPath= "\"$INSTDIR\hover-monitor-service.exe\"" start= auto DisplayName= "Hover Monitor PawnIO Service"'
  Pop $0
  ; If create failed (e.g. the service still exists as a pending delete or a
  ; leftover registration), update the existing service's binPath instead.
  IntCmp $0 0 service_config_done_${HM_POSTINSTALL_BASE} 0 0
  nsExec::ExecToLog '"$SYSDIR\sc.exe" config HoverMonitorService binPath= "\"$INSTDIR\hover-monitor-service.exe\"" start= auto DisplayName= "Hover Monitor PawnIO Service"'
  Pop $0
service_config_done_${HM_POSTINSTALL_BASE}:
  nsExec::ExecToLog '"$SYSDIR\sc.exe" description HoverMonitorService "Provides unprivileged CPU telemetry over a local named pipe via PawnIO."'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\sc.exe" failure HoverMonitorService reset= 86400 actions= restart/5000/restart/5000/""/0'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\sc.exe" start HoverMonitorService'
  Pop $0

skip_service_${HM_POSTINSTALL_BASE}:
  !undef HM_POSTINSTALL_BASE
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro HM_STOP_AND_DELETE_SERVICE
!macroend

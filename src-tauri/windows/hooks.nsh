; Tauri NSIS hooks: open the AutoSync ports in Windows Firewall (Req 8.5).
; The installer runs elevated (per-machine), so netsh can add the rules.
; TCP 47820 = HTTPS API, UDP 47820 = broadcast discovery, UDP 5353 = mDNS.

!macro NSIS_HOOK_POSTINSTALL
  ; Remove old copies first so reinstalling does not stack duplicates.
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="AutoSync TCP 47820"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="AutoSync UDP 47820"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="AutoSync mDNS"'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="AutoSync TCP 47820" dir=in action=allow protocol=TCP localport=47820 profile=any'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="AutoSync UDP 47820" dir=in action=allow protocol=UDP localport=47820 profile=any'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="AutoSync mDNS" dir=in action=allow protocol=UDP localport=5353 profile=any'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="AutoSync TCP 47820"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="AutoSync UDP 47820"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="AutoSync mDNS"'
!macroend

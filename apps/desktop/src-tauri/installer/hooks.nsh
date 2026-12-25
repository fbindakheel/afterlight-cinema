; The setup program and the MSI never leave two copies behind. Rooms, settings and films are kept either way.
!macro NSIS_HOOK_PREINSTALL
  Push $0
  Push $1
  SetRegView 64
  ReadRegStr $0 HKLM "Software\Afterlight Cinema" "ProductCode"
  ${If} $0 != ""
    ${IfNot} ${Silent}
      MessageBox MB_ICONINFORMATION|MB_OK "Afterlight Cinema is already installed for everyone on this PC. Remove that copy in Windows Settings first. Your rooms and settings stay."
    ${EndIf}
    ; The folder was made just before this. Only an empty one goes.
    SetOutPath "$TEMP"
    RMDir "$INSTDIR"
    SetErrorLevel 2
    Quit
  ${EndIf}
  ReadRegStr $0 HKCU "Software\Afterlight Cinema" "ProductCode"
  ${If} $0 != ""
    DetailPrint "Replacing the copy installed from the MSI"
    ExecWait '"$SYSDIR\msiexec.exe" /x $0 /qn /norestart' $1
    ${If} $1 <> 0
    ${AndIf} $1 <> 3010
      ${IfNot} ${Silent}
        MessageBox MB_ICONEXCLAMATION|MB_OK "The copy installed from the MSI couldn't be removed (code $1). Close Afterlight, then try again."
      ${EndIf}
      SetOutPath "$TEMP"
      RMDir "$INSTDIR"
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
!macroend

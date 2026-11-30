!macro NSIS_HOOK_PREINSTALL
  Push $0
  Push $1
  Push $2
  Push $3

  DetailPrint "Stopping Parcel capture service (if running)..."
  nsExec::ExecToLog '"$SYSDIR\net.exe" stop Parcel'
  Pop $0
  ${If} $0 = 0
    Sleep 500
  ${Else}
    nsExec::ExecToStack '"$SYSDIR\sc.exe" query Parcel'
    Pop $0
    Pop $1
    ${If} $0 = 0
      ${StrLoc} $3 $1 "STOPPED" ">"
      ${If} $3 == ""
        nsExec::ExecToLog '"$SYSDIR\sc.exe" stop Parcel'
        Pop $0
        StrCpy $2 0
        ${Do}
          IntOp $2 $2 + 1
          ${If} $2 > 30
            ${ExitDo}
          ${EndIf}
          Sleep 500
          nsExec::ExecToStack '"$SYSDIR\sc.exe" query Parcel'
          Pop $0
          Pop $1
          ${If} $0 <> 0
            ${ExitDo}
          ${EndIf}
          ${StrLoc} $3 $1 "STOPPED" ">"
          ${If} $3 != ""
            ${ExitDo}
          ${EndIf}
        ${Loop}
        Sleep 500
      ${EndIf}
    ${EndIf}
  ${EndIf}

  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $0

  DetailPrint "Registering Parcel capture service..."
  nsExec::ExecToLog '"$INSTDIR\parcel-service.exe" install'
  Pop $0
  ${If} $0 != 0
    DetailPrint "Failed to register the Parcel capture service (exit code $0)."
    Abort "Failed to register the Parcel capture service (exit code $0)."
  ${EndIf}

  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Push $0

  DetailPrint "Removing Parcel capture service..."
  ${If} ${FileExists} "$INSTDIR\parcel-service.exe"
    nsExec::ExecToLog '"$INSTDIR\parcel-service.exe" uninstall'
    Pop $0
    ${If} $0 = 0
      Sleep 500
    ${EndIf}
  ${Else}
    nsExec::ExecToLog '"$SYSDIR\net.exe" stop Parcel'
    Pop $0
    ${If} $0 = 0
      Sleep 500
    ${EndIf}
    nsExec::ExecToLog '"$SYSDIR\sc.exe" delete Parcel'
    Pop $0
  ${EndIf}

  Pop $0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext all
    RMDir /r "$APPDATA\Parcel"
    SetShellVarContext current
  ${EndIf}
!macroend

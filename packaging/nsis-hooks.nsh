!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SIGNAL V2.1 Preview"
  ${EndIf}
  ; SIGNAL stores its data under the product name, outside Tauri's identifier directory.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    Delete "$APPDATA\SIGNAL\config.json"
    Delete "$APPDATA\SIGNAL\config.corrupt-*.json"
    RMDir "$APPDATA\SIGNAL"
    ; Retry profile removal briefly in case WebView2 teardown or Defender holds a transient lock.
    Push $R0
    ${For} $R0 1 10
      RMDir /r "$LOCALAPPDATA\SIGNAL\profiles"
      ${IfNot} ${FileExists} "$LOCALAPPDATA\SIGNAL\profiles\*.*"
        ${ExitFor}
      ${EndIf}
      Sleep 500
    ${Next}
    Pop $R0
    RMDir /r "$LOCALAPPDATA\SIGNAL\runs"
    RMDir /r "$LOCALAPPDATA\SIGNAL\logs"
    RMDir /r "$LOCALAPPDATA\SIGNAL\bridge"
    RMDir "$LOCALAPPDATA\SIGNAL"
  ${EndIf}
!macroend

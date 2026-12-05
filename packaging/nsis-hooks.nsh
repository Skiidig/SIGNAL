!macro NSIS_HOOK_POSTUNINSTALL
  ; SIGNAL stores its data under the product name, outside Tauri's identifier directory.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    Delete "$APPDATA\SIGNAL\config.json"
    Delete "$APPDATA\SIGNAL\config.corrupt-*.json"
    RMDir "$APPDATA\SIGNAL"
    RMDir /r "$LOCALAPPDATA\SIGNAL\logs"
    RMDir /r "$LOCALAPPDATA\SIGNAL\bridge"
    RMDir "$LOCALAPPDATA\SIGNAL"
  ${EndIf}
!macroend

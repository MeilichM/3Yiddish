; Shreiber was called 3Yiddish up to 0.7.2, and Windows knows an app by its name: without this,
; installing Shreiber (or updating to it with the Update button) would leave 3Yiddish installed
; beside it. So Shreiber takes its place: starting at sign-in moves over, and the old program and
; its shortcuts go. Models, settings and history stay: they live in the data folders, which the
; old uninstaller keeps when it runs silently.
!define OLD_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\3Yiddish"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"

!macro NSIS_HOOK_POSTINSTALL
  Push $R0
  Push $R1
  ReadRegStr $R0 HKCU "${OLD_UNINSTKEY}" "InstallLocation"
  ${If} $R0 != ""
    ; Written with quotes around it.
    StrCpy $R1 $R0 1
    ${If} $R1 == '"'
      StrCpy $R0 $R0 "" 1
      StrCpy $R0 $R0 -1
    ${EndIf}
    ; It may still be running in the tray.
    nsExec::Exec 'taskkill /F /IM 3yiddish-desktop.exe'
    Pop $R1
    ; Started at sign-in: Shreiber is now, in the form the app itself writes (autostart plugin).
    ReadRegStr $R1 HKCU "${RUNKEY}" "3Yiddish"
    ${If} $R1 != ""
      WriteRegStr HKCU "${RUNKEY}" "${PRODUCTNAME}" "$INSTDIR\${MAINBINARYNAME}.exe --hidden"
    ${EndIf}
    ; The old uninstaller deletes the 3Yiddish shortcuts, and an update (the Update button) makes
    ; no new ones: Shreiber gets one wherever 3Yiddish had one.
    ${If} ${FileExists} "$SMPROGRAMS\3Yiddish.lnk"
    ${AndIfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${If} ${FileExists} "$DESKTOP\3Yiddish.lnk"
    ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
    ; Silent: no questions, and the box that deletes the app's data stays unticked. _?= makes
    ; ExecWait wait for it (and leaves the uninstaller itself, removed after).
    ${If} ${FileExists} "$R0\uninstall.exe"
      ExecWait '"$R0\uninstall.exe" /S _?=$R0'
      Delete "$R0\uninstall.exe"
      ; Older versions put the terminal program here too, which the uninstaller doesn't know.
      ; Named files only: never a recursive delete of a folder read from the registry.
      Delete "$R0\bin\3yiddish.exe"
      RMDir "$R0\bin"
      RMDir "$R0"
    ${EndIf}
    ; Pinned to the taskbar or Start, the old shortcut now points nowhere.
    Delete "$SMPROGRAMS\3Yiddish.lnk"
    Delete "$DESKTOP\3Yiddish.lnk"
    ; Whatever the uninstaller left behind.
    DeleteRegKey HKCU "${OLD_UNINSTKEY}"
    DeleteRegValue HKCU "${RUNKEY}" "3Yiddish"
  ${EndIf}
  Pop $R1
  Pop $R0
!macroend

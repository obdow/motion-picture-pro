; Installs the app for one user, without administrator rights. package.sh runs this.
; It replaces version 1, which has the same name, and the first betas of version 2, which were called "Motion Picture Pro".
; Projects, settings and caches are never touched.
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!define APP "Motion Picture Pro"
!define EXE "Motion Picture Pro.exe"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MotionPicturePro"
!define PROG "MotionPicturePro.Project"
Name "${APP}"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Motion Picture Pro"
InstallDirRegKey HKCU "Software\Motion Picture Pro" "InstallDir"
SetCompressor /SOLID lzma
SetCompressorDictSize 64
ManifestDPIAware true
BrandingText "${APP}"
VIProductVersion "${NUMBERS}"
VIAddVersionKey ProductName "${APP}"
VIAddVersionKey FileDescription "${APP} setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey LegalCopyright "Motion Picture Pro contributors, GPL-3.0-or-later"
!define MUI_ICON "${ROOT}/native/assets/icon.ico"
!define MUI_UNICON "${ROOT}/native/assets/icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_LICENSEPAGE_BUTTON "Next"
!define MUI_LICENSEPAGE_TEXT_BOTTOM "Motion Picture Pro is free software. You do not need to accept this license to use it."
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInUpdate
!insertmacro MUI_PAGE_LICENSE "${ROOT}/LICENSE"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
; The app starts its own update with /UPDATE. The license and the folder were settled the first time, and the app needs a
; moment to close.
Var Update
Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  IfErrors 0 yes
  StrCpy $Update 0
  Return
  yes:
  StrCpy $Update 60
FunctionEnd
Function SkipInUpdate
  StrCmp $Update 0 show
  Abort
  show:
FunctionEnd
!macro WaitClosed
  retry:
  IfFileExists "$INSTDIR\${EXE}" 0 closed
  ClearErrors
  FileOpen $0 "$INSTDIR\${EXE}" a
  IfErrors 0 free
  ; Empty or 0 means that nobody waits for the app to close by itself.
  IntCmp $Update 0 ask ask
  IntOp $Update $Update - 1
  Sleep 500
  Goto retry
  ask:
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is open. Save your work, close it, then choose Retry." /SD IDCANCEL IDRETRY retry
  Abort
  free:
  FileClose $0
  closed:
!macroend
; Runs the uninstaller of an older copy. NAME is its folder in the registry, FILE is only there in that older copy.
!macro Replace NAME FILE ID
  ReadRegStr $R0 HKCU "Software\${NAME}" "InstallDir"
  StrCmp $R0 "" gone${ID}
  IfFileExists "$R0\${FILE}" 0 gone${ID}
  IfFileExists "$R0\Uninstall.exe" 0 gone${ID}
  again${ID}:
  DetailPrint "Removing the earlier version"
  ExecWait '"$R0\Uninstall.exe" /S _?=$R0'
  IfFileExists "$R0\${FILE}" 0 clean${ID}
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "The earlier version of ${APP} is open. Save your work, close it, then choose Retry." /SD IDCANCEL IDRETRY again${ID}
  Abort
  clean${ID}:
  Delete "$R0\Uninstall.exe"
  RMDir "$R0"
  gone${ID}:
!macroend
Section
  !insertmacro WaitClosed
  !insertmacro Replace "Motion Picture Pro 2" "Motion Picture Pro 2.exe" beta
  !insertmacro Replace "Motion Picture Pro" "resources\app.asar" one
  SetOutPath "$INSTDIR"
  File /r "${FILES}/*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
  CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "Software\Motion Picture Pro" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Classes\${PROG}" "" "Motion Picture Pro project"
  WriteRegStr HKCU "Software\Classes\${PROG}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\Classes\${PROG}\shell\open" "FriendlyAppName" "${APP}"
  WriteRegStr HKCU "Software\Classes\${PROG}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\.mppro\OpenWithProgids" "${PROG}" ""
  WriteRegStr HKCU "Software\Classes\.rwproj\OpenWithProgids" "${PROG}" ""
  ReadRegStr $0 HKCU "Software\Classes\.mppro" ""
  StrCmp $0 "" 0 taken
  WriteRegStr HKCU "Software\Classes\.mppro" "" "${PROG}"
  taken:
  ReadRegStr $0 HKCU "Software\Classes\.rwproj" ""
  StrCmp $0 "" 0 taken2
  WriteRegStr HKCU "Software\Classes\.rwproj" "" "${PROG}"
  taken2:
  WriteRegStr HKCU "${KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "Motion Picture Pro contributors"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" "$0"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
!macro Forget EXT
  DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "${PROG}"
  ReadRegStr $0 HKCU "Software\Classes\${EXT}" ""
  StrCmp $0 "${PROG}" 0 +2
  DeleteRegValue HKCU "Software\Classes\${EXT}" ""
!macroend
Section "Uninstall"
  !insertmacro WaitClosed
  ; Only files that setup installed are removed, so anything else in the folder is left alone.
  !include "${LIST}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  !insertmacro Forget ".mppro"
  !insertmacro Forget ".rwproj"
  DeleteRegKey HKCU "Software\Classes\${PROG}"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\Motion Picture Pro"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

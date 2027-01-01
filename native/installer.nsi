; Installs Motion Picture Pro and Motion Graphics Pro for one user, without administrator rights. package.sh runs this.
; It replaces version 1, which has the same name, and the first betas of version 2, which were called "Motion Picture Pro 2".
; Projects, settings and caches are never touched.
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!define APP "Motion Picture Pro"
!define EXE "Motion Picture Pro.exe"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MotionPicturePro"
!define PROG "MotionPicturePro.Project"
; The second program of the suite. Both share the large files.
!define APP2 "Motion Graphics Pro"
!define EXE2 "Motion Graphics Pro.exe"
!define PROG2 "MotionGraphicsPro.Project"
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
!macro WaitClosed NAME FILE ID
  retry${ID}:
  IfFileExists "$INSTDIR\${FILE}" 0 closed${ID}
  ClearErrors
  FileOpen $0 "$INSTDIR\${FILE}" a
  IfErrors 0 free${ID}
  ; Empty or 0 means that nobody waits for the app to close by itself.
  IntCmp $Update 0 ask${ID} ask${ID}
  IntOp $Update $Update - 1
  Sleep 500
  Goto retry${ID}
  ask${ID}:
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NAME} is open. Save your work, close it, then choose Retry." /SD IDCANCEL IDRETRY retry${ID}
  Abort
  free${ID}:
  FileClose $0
  closed${ID}:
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
  !insertmacro WaitClosed "${APP}" "${EXE}" a
  !insertmacro WaitClosed "${APP2}" "${EXE2}" b
  !insertmacro Replace "Motion Picture Pro 2" "Motion Picture Pro 2.exe" beta
  !insertmacro Replace "Motion Picture Pro" "resources\app.asar" one
  SetOutPath "$INSTDIR"
  File /r "${FILES}/*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
  CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}"
  CreateShortCut "$SMPROGRAMS\${APP2}.lnk" "$INSTDIR\${EXE2}"
  CreateShortCut "$DESKTOP\${APP2}.lnk" "$INSTDIR\${EXE2}"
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
  WriteRegStr HKCU "Software\Classes\${PROG2}" "" "Motion Graphics Pro project"
  WriteRegStr HKCU "Software\Classes\${PROG2}\DefaultIcon" "" "$INSTDIR\${EXE2},0"
  WriteRegStr HKCU "Software\Classes\${PROG2}\shell\open" "FriendlyAppName" "${APP2}"
  WriteRegStr HKCU "Software\Classes\${PROG2}\shell\open\command" "" '"$INSTDIR\${EXE2}" "%1"'
  WriteRegStr HKCU "Software\Classes\.mgpro\OpenWithProgids" "${PROG2}" ""
  ReadRegStr $0 HKCU "Software\Classes\.mgpro" ""
  StrCmp $0 "" 0 taken3
  WriteRegStr HKCU "Software\Classes\.mgpro" "" "${PROG2}"
  taken3:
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
!macro Forget EXT ID
  DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "${ID}"
  ReadRegStr $0 HKCU "Software\Classes\${EXT}" ""
  StrCmp $0 "${ID}" 0 +2
  DeleteRegValue HKCU "Software\Classes\${EXT}" ""
!macroend
Section "Uninstall"
  !insertmacro WaitClosed "${APP}" "${EXE}" a
  !insertmacro WaitClosed "${APP2}" "${EXE2}" b
  ; Only files that setup installed are removed, so anything else in the folder is left alone.
  !include "${LIST}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  Delete "$SMPROGRAMS\${APP2}.lnk"
  Delete "$DESKTOP\${APP2}.lnk"
  !insertmacro Forget ".mppro" "${PROG}"
  !insertmacro Forget ".rwproj" "${PROG}"
  !insertmacro Forget ".mgpro" "${PROG2}"
  DeleteRegKey HKCU "Software\Classes\${PROG}"
  DeleteRegKey HKCU "Software\Classes\${PROG2}"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\Motion Picture Pro"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

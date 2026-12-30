; Installs version 2 beside version 1.4, for one user, without administrator rights. package.sh runs this.
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!define APP "Motion Picture Pro 2"
!define EXE "Motion Picture Pro 2.exe"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MotionPicturePro2"
!define PROG "MotionPicturePro2.Project"
Name "${APP}"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Motion Picture Pro 2"
InstallDirRegKey HKCU "Software\Motion Picture Pro 2" "InstallDir"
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
!insertmacro MUI_PAGE_LICENSE "${ROOT}/LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!macro WaitClosed
  retry:
  IfFileExists "$INSTDIR\${EXE}" 0 closed
  ClearErrors
  FileOpen $0 "$INSTDIR\${EXE}" a
  IfErrors 0 free
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is open. Save your work, close it, then choose Retry." /SD IDCANCEL IDRETRY retry
  Abort
  free:
  FileClose $0
  closed:
!macroend
Section
  !insertmacro WaitClosed
  SetOutPath "$INSTDIR"
  File /r "${FILES}/*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
  CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "Software\Motion Picture Pro 2" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Classes\${PROG}" "" "Motion Picture Pro project"
  WriteRegStr HKCU "Software\Classes\${PROG}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\Classes\${PROG}\shell\open" "FriendlyAppName" "${APP}"
  WriteRegStr HKCU "Software\Classes\${PROG}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  ; Projects keep opening in version 1.4 when it is installed. Version 2 is offered under "Open with".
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
  DeleteRegKey HKCU "Software\Motion Picture Pro 2"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

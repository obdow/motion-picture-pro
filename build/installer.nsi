Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!define APP "Motion Picture Pro"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MotionPicturePro"
Name "${APP}"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Motion Picture Pro"
InstallDirRegKey HKCU "Software\Motion Picture Pro" "InstallDir"
SetCompressor /SOLID lzma
SetCompressorDictSize 64
ManifestDPIAware true
BrandingText "${APP} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${APP}"
VIAddVersionKey FileDescription "${APP} setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey LegalCopyright "Motion Picture Pro contributors, GPL-3.0-or-later"
!define MUI_ICON "${ROOT}/build/icon.ico"
!define MUI_UNICON "${ROOT}/build/icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Motion Picture Pro.exe"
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
  IfFileExists "$INSTDIR\Motion Picture Pro.exe" 0 closed
  ClearErrors
  FileOpen $0 "$INSTDIR\Motion Picture Pro.exe" a
  IfErrors 0 free
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Motion Picture Pro is open. Save your work, close it, then choose Retry." /SD IDCANCEL IDRETRY retry
  Abort
  free:
  FileClose $0
  closed:
!macroend
; Versions up to 1.1 were called Reelwright and installed separately. Replace that copy. Projects and settings are not touched.
!macro RemoveReelwright
  ReadRegStr $R0 HKCU "Software\Reelwright" "InstallDir"
  StrCmp $R0 "" oldgone
  IfFileExists "$R0\Uninstall.exe" 0 oldgone
  IfFileExists "$R0\Reelwright.exe" 0 oldclosed
  oldretry:
  ClearErrors
  FileOpen $0 "$R0\Reelwright.exe" a
  IfErrors 0 oldfree
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Reelwright, the earlier version of ${APP}, is open. Save your work, close it, then choose Retry." /SD IDCANCEL IDRETRY oldretry
  Abort
  oldfree:
  FileClose $0
  oldclosed:
  DetailPrint "Removing Reelwright, the earlier version"
  ExecWait '"$R0\Uninstall.exe" /S _?=$R0'
  Delete "$R0\Uninstall.exe"
  RMDir "$R0"
  oldgone:
!macroend
Section
  !insertmacro WaitClosed
  !insertmacro RemoveReelwright
  SetOutPath "$INSTDIR"
  File /r "${SRC}/*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\Motion Picture Pro.lnk" "$INSTDIR\Motion Picture Pro.exe"
  CreateShortCut "$DESKTOP\Motion Picture Pro.lnk" "$INSTDIR\Motion Picture Pro.exe"
  WriteRegStr HKCU "Software\Motion Picture Pro" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Classes\.mppro" "" "MotionPicturePro.Project"
  WriteRegStr HKCU "Software\Classes\.rwproj" "" "MotionPicturePro.Project"
  WriteRegStr HKCU "Software\Classes\MotionPicturePro.Project" "" "Motion Picture Pro project"
  WriteRegStr HKCU "Software\Classes\MotionPicturePro.Project\DefaultIcon" "" "$INSTDIR\Motion Picture Pro.exe,0"
  WriteRegStr HKCU "Software\Classes\MotionPicturePro.Project\shell\open\command" "" '"$INSTDIR\Motion Picture Pro.exe" "%1"'
  WriteRegStr HKCU "${KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "Motion Picture Pro contributors"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\Motion Picture Pro.exe"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" "$0"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
Section "Uninstall"
  !insertmacro WaitClosed
  ; Only files that setup installed are removed, so anything else in the folder is left alone.
  !include "${LIST}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Motion Picture Pro.lnk"
  Delete "$DESKTOP\Motion Picture Pro.lnk"
  DeleteRegKey HKCU "Software\Classes\MotionPicturePro.Project"
  DeleteRegKey HKCU "Software\Classes\.mppro"
  DeleteRegKey HKCU "Software\Classes\.rwproj"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\Motion Picture Pro"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

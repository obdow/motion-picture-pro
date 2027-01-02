; Installs Motion Picture Pro and Motion Graphics Pro for one user, without administrator rights. package.sh runs this.
; It replaces version 1, which has the same name, and the first betas of version 2, which were called "Motion Picture Pro 2".
; Projects, settings and caches are never touched.
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include Sections.nsh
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
; The app that the last page offers to start.
Var Run
!define MUI_FINISHPAGE_TITLE "Setup is finished"
!define MUI_FINISHPAGE_TEXT "You can open your apps from the Start menu or the desktop."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Open $Run"
!define MUI_FINISHPAGE_RUN_FUNCTION RunIt
!define MUI_COMPONENTSPAGE_TEXT_DESCRIPTION_INFO "Point at an app to see what it is for."
!define MUI_LICENSEPAGE_BUTTON "Next"
!define MUI_LICENSEPAGE_TEXT_BOTTOM "Motion Picture Pro is free software. You do not need to accept this license to use it."
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInUpdate
!insertmacro MUI_PAGE_LICENSE "${ROOT}/LICENSE"
!define MUI_PAGE_HEADER_TEXT "Choose apps"
!define MUI_PAGE_HEADER_SUBTEXT "Install both, or only the one you need."
!define MUI_COMPONENTSPAGE_TEXT_TOP "An app that is installed and not ticked here is removed. Your projects and settings stay. Run this setup again to change your choice."
!define MUI_COMPONENTSPAGE_TEXT_COMPLIST "Apps:"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInUpdate
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE NeedsOne
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_HEADER_TEXT "Choose a folder"
!define MUI_PAGE_HEADER_SUBTEXT "The usual one is fine for most people."
!define MUI_DIRECTORYPAGE_TEXT_TOP "To install in another folder, click Browse. Click Install to start."
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE NameRun
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
; The app starts its own update with /UPDATE. The license and the folder were settled the first time, and the app needs a
; moment to close.
Var Update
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
; What people left out the last time stays away in updates. Nothing written down means both.
!macro Keep SECTION VALUE
  ReadRegStr $0 HKCU "Software\Motion Picture Pro" "${VALUE}"
  ${If} $0 == "no"
    !insertmacro UnselectSection ${SECTION}
  ${EndIf}
!macroend
; The start menu, the desktop and the project files of one program. OLD is another ending that it opens, or the same.
!macro Register NAME FILE ID EXT OLD WHAT
  CreateShortCut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${FILE}"
  CreateShortCut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${FILE}"
  WriteRegStr HKCU "Software\Classes\${ID}" "" "${WHAT}"
  WriteRegStr HKCU "Software\Classes\${ID}\DefaultIcon" "" "$INSTDIR\${FILE},0"
  WriteRegStr HKCU "Software\Classes\${ID}\shell\open" "FriendlyAppName" "${NAME}"
  WriteRegStr HKCU "Software\Classes\${ID}\shell\open\command" "" '"$INSTDIR\${FILE}" "%1"'
  !insertmacro Own "${EXT}" "${ID}"
  !insertmacro Own "${OLD}" "${ID}"
!macroend
!macro Own EXT ID
  WriteRegStr HKCU "Software\Classes\${EXT}\OpenWithProgids" "${ID}" ""
  ReadRegStr $0 HKCU "Software\Classes\${EXT}" ""
  StrCmp $0 "" 0 +2
  WriteRegStr HKCU "Software\Classes\${EXT}" "" "${ID}"
!macroend
!macro Forget EXT ID
  DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "${ID}"
  ReadRegStr $0 HKCU "Software\Classes\${EXT}" ""
  StrCmp $0 "${ID}" 0 +2
  DeleteRegValue HKCU "Software\Classes\${EXT}" ""
!macroend
!macro Unregister NAME ID EXT OLD
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  !insertmacro Forget "${EXT}" "${ID}"
  !insertmacro Forget "${OLD}" "${ID}"
  DeleteRegKey HKCU "Software\Classes\${ID}"
!macroend
; What both programs need.
Section "-Shared"
  !insertmacro WaitClosed "${APP}" "${EXE}" a
  !insertmacro WaitClosed "${APP2}" "${EXE2}" b
  !insertmacro Replace "Motion Picture Pro 2" "Motion Picture Pro 2.exe" beta
  !insertmacro Replace "Motion Picture Pro" "resources\app.asar" one
  SetOutPath "$INSTDIR"
  File /r /x "${EXE}" /x "${EXE2}" "${FILES}/*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Motion Picture Pro" "InstallDir" "$INSTDIR"
SectionEnd
Section "${APP}" PICTURE
  SetOutPath "$INSTDIR"
  File "${FILES}/${EXE}"
  !insertmacro Register "${APP}" "${EXE}" "${PROG}" ".mppro" ".rwproj" "Motion Picture Pro project"
SectionEnd
Section "${APP2}" GRAPHICS
  SetOutPath "$INSTDIR"
  File "${FILES}/${EXE2}"
  !insertmacro Register "${APP2}" "${EXE2}" "${PROG2}" ".mgpro" ".mgpro" "Motion Graphics Pro project"
SectionEnd
; Takes away what is not wanted any more, and tells Windows what is there. R1 is the name in its list of apps, R2 the icon.
Section "-Finish"
  StrCpy $R1 "${APP} and ${APP2}"
  StrCpy $R2 "${EXE}"
  WriteRegStr HKCU "Software\Motion Picture Pro" "Picture" "yes"
  WriteRegStr HKCU "Software\Motion Picture Pro" "Graphics" "yes"
  ${IfNot} ${SectionIsSelected} ${GRAPHICS}
    Delete "$INSTDIR\${EXE2}"
    !insertmacro Unregister "${APP2}" "${PROG2}" ".mgpro" ".mgpro"
    WriteRegStr HKCU "Software\Motion Picture Pro" "Graphics" "no"
    StrCpy $R1 "${APP}"
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${PICTURE}
    Delete "$INSTDIR\${EXE}"
    !insertmacro Unregister "${APP}" "${PROG}" ".mppro" ".rwproj"
    WriteRegStr HKCU "Software\Motion Picture Pro" "Picture" "no"
    StrCpy $R1 "${APP2}"
    StrCpy $R2 "${EXE2}"
  ${EndIf}
  WriteRegStr HKCU "${KEY}" "DisplayName" "$R1"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "Motion Picture Pro contributors"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\$R2"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" "$0"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
LangString AboutPicture ${LANG_ENGLISH} "The video editor."
LangString AboutGraphics ${LANG_ENGLISH} "Titles, logos and other moving graphics. The editor shows finished graphics without it, but can't change them."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${PICTURE} $(AboutPicture)
  !insertmacro MUI_DESCRIPTION_TEXT ${GRAPHICS} $(AboutGraphics)
!insertmacro MUI_FUNCTION_DESCRIPTION_END
; /APPS=picture, /APPS=graphics or /APPS=both chooses without a window, together with /S.
Function .onInit
  !insertmacro Keep ${PICTURE} "Picture"
  !insertmacro Keep ${GRAPHICS} "Graphics"
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/APPS=" $1
  ${IfNot} ${Errors}
    !insertmacro SelectSection ${PICTURE}
    !insertmacro SelectSection ${GRAPHICS}
    ${If} $1 == "picture"
      !insertmacro UnselectSection ${GRAPHICS}
    ${ElseIf} $1 == "graphics"
      !insertmacro UnselectSection ${PICTURE}
    ${EndIf}
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  IfErrors 0 yes
  StrCpy $Update 0
  Return
  yes:
  StrCpy $Update 60
FunctionEnd
Function NeedsOne
  ${IfNot} ${SectionIsSelected} ${PICTURE}
  ${AndIfNot} ${SectionIsSelected} ${GRAPHICS}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Choose at least one app. To remove both, use Settings > Apps in Windows."
    Abort
  ${EndIf}
FunctionEnd
Function NameRun
  StrCpy $Run "${APP}"
  ${IfNot} ${SectionIsSelected} ${PICTURE}
    StrCpy $Run "${APP2}"
  ${EndIf}
FunctionEnd
Function RunIt
  Exec '"$INSTDIR\$Run.exe"'
FunctionEnd
Section "Uninstall"
  !insertmacro WaitClosed "${APP}" "${EXE}" a
  !insertmacro WaitClosed "${APP2}" "${EXE2}" b
  ; Only files that setup installed are removed, so anything else in the folder is left alone.
  !include "${LIST}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  !insertmacro Unregister "${APP}" "${PROG}" ".mppro" ".rwproj"
  !insertmacro Unregister "${APP2}" "${PROG2}" ".mgpro" ".mgpro"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\Motion Picture Pro"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

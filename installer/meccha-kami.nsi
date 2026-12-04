Unicode true

!include "MUI2.nsh"
!include "x64.nsh"

!define APP_NAME "meccha kami"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\meccha-kami"
!ifndef APP_EXE
    !define APP_EXE "..\target\release\meccha-kami.exe"
!endif
!getdllversion /productversion "${APP_EXE}" AppVersion_
!define APP_VERSION "${AppVersion_1}.${AppVersion_2}.${AppVersion_3}"

Name "${APP_NAME}"
OutFile "..\meccha-kami-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma

VIProductVersion "${APP_VERSION}.${AppVersion_4}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "..\assets\meccha-kami.ico"
!define MUI_UNICON "..\assets\meccha-kami.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\meccha-kami.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "${APP_NAME} requires 64-bit Windows." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
FunctionEnd

Section "${APP_NAME}"
    SetOutPath "$INSTDIR"
    SetOverwrite try
    ClearErrors
    File /oname=meccha-kami.exe "${APP_EXE}"
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONSTOP "Setup could not replace the application. Close ${APP_NAME} and run Setup again." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    SetOverwrite on
    File "..\assets\noto-sans-jp-OFL.txt"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\meccha-kami.exe"

    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\meccha-kami.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    Delete "$INSTDIR\meccha-kami.exe"
    ${If} ${FileExists} "$INSTDIR\meccha-kami.exe"
        MessageBox MB_OK|MB_ICONSTOP "Close ${APP_NAME} before uninstalling." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}

    Delete "$INSTDIR\noto-sans-jp-OFL.txt"
    Delete "$INSTDIR\Uninstall.exe"
    Delete "$SMPROGRAMS\${APP_NAME}.lnk"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    RMDir "$INSTDIR"
SectionEnd

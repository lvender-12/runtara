Unicode true
!include "MUI2.nsh"

!define APP_NAME "Runtara"
!define APP_VERSION "0.4.0"
!define APP_EXE "runtara.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Runtara"

RequestExecutionLevel admin
Name "${APP_NAME}"
OutFile "Runtara-Setup.exe"
InstallDir "C:\Runtara"
InstallDirRegKey HKLM "${UNINSTALL_KEY}" "InstallLocation"
ShowInstDetails show

!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Launch Runtara"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchRuntara
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  SetShellVarContext all
  SetRegView 64
FunctionEnd

Function LaunchRuntara
  SetOutPath "$INSTDIR"
  Exec '"$INSTDIR\${APP_EXE}"'
FunctionEnd

Section "Runtara application" SEC_MAIN
  SetShellVarContext all
  SetRegView 64
  Delete "$INSTDIR\package\manifests\*.toml"
  RMDir "$INSTDIR\package\manifests"
  RMDir "$INSTDIR\package"
  ; Remove only legacy bundled tool manifests; keep installed tools under tools/.
  Delete "$INSTDIR\tools\manifests\*.toml"
  RMDir "$INSTDIR\tools\manifests"
  SetOutPath "$INSTDIR"
  File "..\target\release\runtara.exe"
  FileOpen $0 "$INSTDIR\.runtara-root" w
  FileClose $0
  CreateDirectory "$INSTDIR\config"
  CreateDirectory "$INSTDIR\bin"
  CreateDirectory "$INSTDIR\tools"
  CreateDirectory "$INSTDIR\downloads"
  CreateDirectory "$INSTDIR\data"
  CreateDirectory "$INSTDIR\data\mysql"
  CreateDirectory "$INSTDIR\data\mariadb"
  CreateDirectory "$INSTDIR\data\redis"
  CreateDirectory "$INSTDIR\data\postgresql"
  CreateDirectory "$INSTDIR\logs"
  ExecWait '"$SYSDIR\icacls.exe" "$INSTDIR\config" /grant *S-1-5-32-545:(OI)(CI)M /T /C'
  ExecWait '"$SYSDIR\icacls.exe" "$INSTDIR\bin" /grant *S-1-5-32-545:(OI)(CI)M /T /C'
  ExecWait '"$SYSDIR\icacls.exe" "$INSTDIR\tools" /grant *S-1-5-32-545:(OI)(CI)M /T /C'
  ExecWait '"$SYSDIR\icacls.exe" "$INSTDIR\downloads" /grant *S-1-5-32-545:(OI)(CI)M /T /C'
  ExecWait '"$SYSDIR\icacls.exe" "$INSTDIR\data" /grant *S-1-5-32-545:(OI)(CI)M /T /C'
  ExecWait '"$SYSDIR\icacls.exe" "$INSTDIR\logs" /grant *S-1-5-32-545:(OI)(CI)M /T /C'
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Runtara"
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMPROGRAMS\Runtara\Runtara.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0 SW_SHOWNORMAL
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Lvender"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" "$\"$INSTDIR\Uninstall.exe$\""
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section /o "Create a Desktop Shortcut" SEC_DESKTOP
  SetShellVarContext all
  SetOutPath "$INSTDIR"
  CreateShortCut "$DESKTOP\Runtara.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0 SW_SHOWNORMAL
SectionEnd

Section "Uninstall"
  SetShellVarContext all
  SetRegView 64
  Delete "$SMPROGRAMS\Runtara\Runtara.lnk"
  RMDir "$SMPROGRAMS\Runtara"
  Delete "$DESKTOP\Runtara.lnk"
  DeleteRegKey HKLM "${UNINSTALL_KEY}"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$INSTDIR\package\manifests\*.toml"
  RMDir "$INSTDIR\package\manifests"
  RMDir "$INSTDIR\package"
  Delete "$INSTDIR\tools\manifests\*.toml"
  RMDir "$INSTDIR\tools\manifests"
  RMDir "$INSTDIR\tools"
  Delete "$INSTDIR\.runtara-root"
  RMDir "$INSTDIR"
SectionEnd

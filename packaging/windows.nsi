Unicode true
!include "MUI2.nsh"
Name "OpenConnect EZ"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES64\OpenConnect EZ"
RequestExecutionLevel admin
Icon "../assets/AppIcon.ico"
UninstallIcon "../assets/AppIcon.ico"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "OpenConnect EZ"
VIAddVersionKey "FileDescription" "OpenConnect EZ installer"
VIAddVersionKey "FileVersion" "${VERSION}"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Section "OpenConnect EZ" SEC_MAIN
  SetRegView 64
  SetOutPath "$INSTDIR"
  File /r "${APP_DIR}/*"
  Delete "$INSTDIR\engine\bin\openconnect.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\OpenConnect EZ.lnk" "$INSTDIR\openconnect-ez.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenConnectEZ" "DisplayName" "OpenConnect EZ"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenConnectEZ" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenConnectEZ" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
  SetRegView 64
  Delete "$SMPROGRAMS\OpenConnect EZ.lnk"
  RMDir /r "$INSTDIR\engine"
  Delete "$INSTDIR\openconnect-ez.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\MaterialDesign-LICENSE.txt"
  Delete "$INSTDIR\Apache-2.0.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenConnectEZ"
SectionEnd

; Pemasang per pengguna: tidak perlu hak admin.
Unicode true
!include "MUI2.nsh"
Name "Synaptic Code"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Synaptic Code"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "../assets/icon.ico"
!define MUI_UNICON "../assets/icon.ico"
!define UN "Software\Microsoft\Windows\CurrentVersion\Uninstall\SynapticCode"
!define MUI_FINISHPAGE_RUN "$INSTDIR\synaptic-code.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Indonesian"
Section
  SetOutPath "$INSTDIR"
  File "${EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Synaptic Code.lnk" "$INSTDIR\synaptic-code.exe"
  CreateShortcut "$DESKTOP\Synaptic Code.lnk" "$INSTDIR\synaptic-code.exe"
  WriteRegStr HKCU "${UN}" "DisplayName" "Synaptic Code"
  WriteRegStr HKCU "${UN}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UN}" "DisplayIcon" "$INSTDIR\synaptic-code.exe"
  WriteRegStr HKCU "${UN}" "UninstallString" '"$INSTDIR\uninstall.exe"'
SectionEnd
Section "Uninstall"
  Delete "$INSTDIR\synaptic-code.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Synaptic Code.lnk"
  Delete "$DESKTOP\Synaptic Code.lnk"
  DeleteRegKey HKCU "${UN}"
SectionEnd

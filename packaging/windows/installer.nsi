; Spire Visor Windows installer. Running a newer installer over an existing
; install replaces the program files in place; settings in %APPDATA% stay.
; makensis /DVERSION=1.0.0 /DSOURCE=<staged Spire Visor dir> /DOUTFILE=<setup.exe> installer.nsi
Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!ifndef VERSION
  !error "Define VERSION"
!endif
!ifndef SOURCE
  !error "Define SOURCE"
!endif
!ifndef OUTFILE
  !error "Define OUTFILE"
!endif

!define APP "Spire Visor"
!define EXE "SpireVisor.exe"
!define REG "Software\${APP}"
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"

Name "${APP}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${REG}" "InstallDir"
BrandingText "${APP} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=0 "ProductName" "${APP}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileDescription" "${APP} Setup"
VIAddVersionKey /LANG=0 "LegalCopyright" "${APP}"

!include "MUI2.nsh"
!define MUI_ICON "spire-visor.ico"
!define MUI_UNICON "spire-visor.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "English"

!macro CloseApp
  ; Terminate running SpireVisor instances without /T so an installer spawned by
  ; the detached updater helper cannot terminate its own ancestor process tree.
  nsExec::Exec 'taskkill /F /IM "${EXE}"'
  Pop $0
  Sleep 1000
!macroend

!macro RemoveProgramFiles
  ; Limit legacy cleanup to an installation carrying our previous entry point.
  IfFileExists "$INSTDIR\resources\app\dist\main\spiresmith-boot.cjs" 0 done_legacy
  RMDir /r "$INSTDIR\resources"
  RMDir /r "$INSTDIR\locales"
  Delete "$INSTDIR\chrome_100_percent.pak"
  Delete "$INSTDIR\chrome_200_percent.pak"
  Delete "$INSTDIR\resources.pak"
  Delete "$INSTDIR\d3dcompiler_47.dll"
  Delete "$INSTDIR\dxcompiler.dll"
  Delete "$INSTDIR\dxil.dll"
  Delete "$INSTDIR\ffmpeg.dll"
  Delete "$INSTDIR\icudtl.dat"
  Delete "$INSTDIR\libEGL.dll"
  Delete "$INSTDIR\libGLESv2.dll"
  Delete "$INSTDIR\snapshot_blob.bin"
  Delete "$INSTDIR\v8_context_snapshot.bin"
  Delete "$INSTDIR\vk_swiftshader.dll"
  Delete "$INSTDIR\vk_swiftshader_icd.json"
  Delete "$INSTDIR\vulkan-1.dll"
  Delete "$INSTDIR\version"
  Delete "$INSTDIR\LICENSES.chromium.html"
  done_legacy:
!macroend

Section "Install"
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  SetOverwrite on
  !insertmacro RemoveProgramFiles
  RMDir /r "$INSTDIR\spirenet-server"
  ClearErrors
  File "${SOURCE}\${EXE}"
  IfErrors 0 exe_written
    ; Transient file lock (antivirus or exiting handle): stop any remaining copy and retry once.
    nsExec::Exec 'taskkill /F /IM "${EXE}"'
    Pop $0
    Sleep 2000
    ClearErrors
    File "${SOURCE}\${EXE}"
    IfErrors 0 exe_written
      SetErrorLevel 2
      Abort "Failed to overwrite ${EXE}"
  exe_written:
  SetOutPath "$INSTDIR\spirenet-server"
  File /r "${SOURCE}\spirenet-server\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "${REG}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${REG}" "Version" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "${APP}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1

  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "${REG}"
  Delete "$INSTDIR\${EXE}"
  RMDir /r "$INSTDIR\spirenet-server"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd

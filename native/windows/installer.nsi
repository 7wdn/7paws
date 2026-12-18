Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Win\COM.nsh"
!include "Win\RestartManager.nsh"

!ifndef VERSION
  !error "VERSION is required"
!endif
!ifndef VERSION_QUAD
  !error "VERSION_QUAD is required"
!endif
!ifndef APP_ARCH
  !error "APP_ARCH is required"
!endif
!ifndef PACKAGE_DIR
  !error "PACKAGE_DIR is required"
!endif
!ifndef OUTPUT_PATH
  !error "OUTPUT_PATH is required"
!endif
!ifndef ICON_PATH
  !error "ICON_PATH is required"
!endif
!ifndef LICENSE_PATH
  !error "LICENSE_PATH is required"
!endif

!define APP_NAME "7paws"
!define PUBLISHER "7wdn"
!define MAIN_EXE "7paws.exe"
!define SETTINGS_EXE "7paws-settings.exe"
; Keep the installer registry keys stable for upgrades.
!define APP_REG_KEY "Software\7paws Native"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\7paws Native"

Var NoShortcuts

Name "${APP_NAME}"
OutFile "${OUTPUT_PATH}"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${APP_REG_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32
CRCCheck on
BrandingText "${APP_NAME} ${VERSION}"
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VERSION_QUAD}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 7wdn"
VIAddVersionKey "CompanyName" "${PUBLISHER}"

!define MUI_ABORTWARNING
!define MUI_ICON "${ICON_PATH}"
!define MUI_UNICON "${ICON_PATH}"
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunApplication
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DesktopShortcut)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(UninstallConfirmText)"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${LICENSE_PATH}"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"

LangString DesktopShortcut ${LANG_ENGLISH} "Create a desktop shortcut"
LangString DesktopShortcut ${LANG_SIMPCHINESE} "创建桌面快捷方式"
LangString DesktopShortcut ${LANG_TRADCHINESE} "建立桌面捷徑"

LangString AppRunning ${LANG_ENGLISH} "7paws is still running. Quit it from the tray and close any AI client using the 7paws MCP server, then click Retry."
LangString AppRunning ${LANG_SIMPCHINESE} "7paws 仍在运行。请从托盘退出小猫，并关闭正在使用 7paws MCP 的 AI 客户端，然后点击“重试”。"
LangString AppRunning ${LANG_TRADCHINESE} "7paws 仍在執行。請從托盤結束小貓，並關閉正在使用 7paws MCP 的 AI 用戶端，然後按一下「重試」。"

LangString AppRunningUninstall ${LANG_ENGLISH} "7paws is still running. Quit it from the tray and close any AI client using the 7paws MCP server, then click Retry."
LangString AppRunningUninstall ${LANG_SIMPCHINESE} "7paws 仍在运行。请从托盘退出小猫，并关闭正在使用 7paws MCP 的 AI 客户端，然后点击“重试”。"
LangString AppRunningUninstall ${LANG_TRADCHINESE} "7paws 仍在執行。請從托盤結束小貓，並關閉正在使用 7paws MCP 的 AI 用戶端，然後按一下「重試」。"

LangString UninstallConfirmText ${LANG_ENGLISH} "This removes the 7paws programs, shortcuts and uninstall entry. Settings and custom cats in %APPDATA%\7paws are kept."
LangString UninstallConfirmText ${LANG_SIMPCHINESE} "将移除 7paws 程序、快捷方式和卸载项；%APPDATA%\7paws 中的设置与自定义猫会保留。"
LangString UninstallConfirmText ${LANG_TRADCHINESE} "將移除 7paws 程式、捷徑與解除安裝項目；%APPDATA%\7paws 中的設定與自訂貓會保留。"

LangString UninstallDone ${LANG_ENGLISH} "7paws was removed. Your settings and custom cats were kept."
LangString UninstallDone ${LANG_SIMPCHINESE} "7paws 已移除，设置与自定义猫已保留。"
LangString UninstallDone ${LANG_TRADCHINESE} "7paws 已移除，設定與自訂貓已保留。"

!macro EnsureApplicationsClosed id functionName message
Function ${functionName}
  ${IfNot} ${FileExists} "$INSTDIR\${MAIN_EXE}"
  ${AndIfNot} ${FileExists} "$INSTDIR\${SETTINGS_EXE}"
    Return
  ${EndIf}

  ${id}_check:
    StrCpy $R7 0
    !insertmacro RestartManager_StartSession $R0
    ${If} $R0 != ""
      !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\${MAIN_EXE}"
      !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\${SETTINGS_EXE}"
      System::Call 'RSTRTMGR::RmGetList(i R0, *i .r2, *i .r3, p 0, *i .r4) i .r1'
      ${If} $1 == 234
        StrCpy $R7 1
      ${ElseIf} $1 == 0
        ${If} $3 > 0
          StrCpy $R7 1
        ${EndIf}
      ${EndIf}
      !insertmacro RestartManager_EndSession $R0
    ${EndIf}

    ${If} $R7 == 0
      Return
    ${EndIf}

    IfSilent ${id}_silent 0
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${message}" IDRETRY ${id}_check IDCANCEL ${id}_abort
    Goto ${id}_abort

  ${id}_silent:
    DetailPrint "${message}"
    SetErrorLevel 1

  ${id}_abort:
    Abort
FunctionEnd
!macroend

!insertmacro EnsureApplicationsClosed install EnsureApplicationsClosed "$(AppRunning)"
!insertmacro EnsureApplicationsClosed uninstall un.EnsureApplicationsClosed "$(AppRunningUninstall)"

!macro IsApplicationShortcut shortcut result
  Push $0
  Push $1
  Push $2
  Push $4
  StrCpy ${result} 0
  StrCpy $0 0
  StrCpy $1 0
  StrCpy $2 ""
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ".r4"
  ${If} $4 == 0
  ${AndIf} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}", .r1).r4'
    ${If} $4 == 0
    ${AndIf} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READ}).r4'
      ${If} $4 == 0
        ${IShellLink::GetPath} $0 '(.r2, ${NSIS_MAX_STRLEN}, 0, 4).r4'
        ${If} $4 == 0
        ${AndIf} $2 == "$INSTDIR\${MAIN_EXE}"
          StrCpy ${result} 1
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $1 P<> 0
    ${IUnknown::Release} $1 ""
  ${EndIf}
  ${If} $0 P<> 0
    ${IUnknown::Release} $0 ""
  ${EndIf}
  Pop $4
  Pop $2
  Pop $1
  Pop $0
!macroend

!macro DeleteApplicationShortcut shortcut
  !insertmacro IsApplicationShortcut "${shortcut}" $R8
  ${If} $R8 == 1
    Delete "${shortcut}"
  ${EndIf}
!macroend

Function .onInit
  SetShellVarContext current
  ${GetOptions} $CMDLINE "/NO_SHORTCUTS" $R0
  ${IfNot} ${Errors}
    StrCpy $NoShortcuts 1
  ${EndIf}

  ; Keep English as the fallback and map every Chinese UI locale explicitly.
  StrCpy $LANGUAGE ${LANG_ENGLISH}
  System::Call 'kernel32::GetUserDefaultUILanguage() i .r0'
  IntOp $1 $0 & 0x3FF
  ${If} $1 == 4
    IntOp $2 $0 >> 10
    IntOp $2 $2 & 0x3F
    ${If} $2 == 1
      StrCpy $LANGUAGE ${LANG_TRADCHINESE}
    ${ElseIf} $2 == 3
      StrCpy $LANGUAGE ${LANG_TRADCHINESE}
    ${ElseIf} $2 == 5
      StrCpy $LANGUAGE ${LANG_TRADCHINESE}
    ${Else}
      StrCpy $LANGUAGE ${LANG_SIMPCHINESE}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext current
  ReadRegStr $0 HKCU "${APP_REG_KEY}" "Installer Language"
  ${If} $0 == ""
    StrCpy $LANGUAGE ${LANG_ENGLISH}
    System::Call 'kernel32::GetUserDefaultUILanguage() i .r0'
    IntOp $1 $0 & 0x3FF
    ${If} $1 == 4
      IntOp $2 $0 >> 10
      IntOp $2 $2 & 0x3F
      ${If} $2 == 1
        StrCpy $LANGUAGE ${LANG_TRADCHINESE}
      ${ElseIf} $2 == 3
        StrCpy $LANGUAGE ${LANG_TRADCHINESE}
      ${ElseIf} $2 == 5
        StrCpy $LANGUAGE ${LANG_TRADCHINESE}
      ${Else}
        StrCpy $LANGUAGE ${LANG_SIMPCHINESE}
      ${EndIf}
    ${EndIf}
  ${Else}
    StrCpy $LANGUAGE $0
  ${EndIf}
FunctionEnd

Function RunApplication
  ExecShell "open" "$INSTDIR\${MAIN_EXE}"
FunctionEnd

Function CreateDesktopShortcut
  ${If} $NoShortcuts != 1
    CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${MAIN_EXE}" "" "$INSTDIR\${MAIN_EXE}" 0 SW_SHOWNORMAL "" "7paws desktop pet"
  ${EndIf}
FunctionEnd

Section "Install"
  SectionIn RO
  SetShellVarContext current
  Call EnsureApplicationsClosed

  ; Replace stale files from the previous installation.
  RMDir /r "$INSTDIR"
  CreateDirectory "$INSTDIR"
  SetOutPath "$INSTDIR"

  File "/oname=${MAIN_EXE}" "${PACKAGE_DIR}\${MAIN_EXE}"
  File "/oname=${SETTINGS_EXE}" "${PACKAGE_DIR}\${SETTINGS_EXE}"
  File "/oname=7paws.ico" "${PACKAGE_DIR}\7paws.ico"
  File "/oname=LICENSE" "${PACKAGE_DIR}\LICENSE"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ${If} $NoShortcuts != 1
    !insertmacro DeleteApplicationShortcut "$SMPROGRAMS\7paws Native.lnk"
    CreateShortcut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${MAIN_EXE}" "" "$INSTDIR\${MAIN_EXE}" 0 SW_SHOWNORMAL "" "7paws desktop pet"
    !insertmacro IsApplicationShortcut "$DESKTOP\7paws Native.lnk" $R8
    ${If} $R8 == 1
      Call CreateDesktopShortcut
      Delete "$DESKTOP\7paws Native.lnk"
    ${EndIf}
  ${EndIf}

  WriteRegStr HKCU "${APP_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APP_REG_KEY}" "Version" "${VERSION}"
  WriteRegStr HKCU "${APP_REG_KEY}" "Architecture" "${APP_ARCH}"
  WriteRegStr HKCU "${APP_REG_KEY}" "Installer Language" "$LANGUAGE"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$\"$INSTDIR\${MAIN_EXE}$\",0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/7wdn/7paws"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "HelpLink" "https://github.com/7wdn/7paws/issues"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Call un.EnsureApplicationsClosed

  ${If} $NoShortcuts != 1
    !insertmacro DeleteApplicationShortcut "$DESKTOP\${APP_NAME}.lnk"
    !insertmacro DeleteApplicationShortcut "$SMPROGRAMS\${APP_NAME}.lnk"
    !insertmacro DeleteApplicationShortcut "$DESKTOP\7paws Native.lnk"
    !insertmacro DeleteApplicationShortcut "$SMPROGRAMS\7paws Native.lnk"
  ${EndIf}
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "7paws"
  ${If} $0 == "$\"$INSTDIR\${MAIN_EXE}$\""
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "7paws"
  ${EndIf}
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${APP_REG_KEY}"

  RMDir /r "$INSTDIR"
  DetailPrint "$(UninstallDone)"
SectionEnd



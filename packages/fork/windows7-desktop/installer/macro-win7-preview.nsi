; Macro Win7 Preview - Isolated Windows 7 SP1 x64 NSIS Installer (Simplified Chinese)
Unicode true

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"
!include "x64.nsh"

!define APP_NAME "Macro Win7 Preview"
!define APP_ID "com.macro.app.win7.preview"
!ifndef APP_VERSION
  !define APP_VERSION "0.1.0"
!endif
!define EXE_NAME "MacroWin7Preview.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define PROTOCOL_KEY "Software\Classes\macro-win7-preview"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUT_SETUP_PATH}"
InstallDir "$LOCALAPPDATA\Programs\MacroWin7Preview"
InstallDirRegKey HKCU "Software\${APP_ID}" "InstallDir"
RequestExecutionLevel user
BrandingText "${APP_NAME} (Windows 7 SP1 x64 独立试验版)"

VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=2052 "CompanyName" "Macro Private Fork"
VIAddVersionKey /LANG=2052 "FileDescription" "${APP_NAME} 安装程序 (Win7 SP1 x64)"
VIAddVersionKey /LANG=2052 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Private Fork PoC"

!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 ${APP_NAME}"
!define MUI_WELCOMEPAGE_TEXT "本向导将在您的计算机上独立安装 ${APP_NAME}（应用标识：${APP_ID}）。$\r$\n$\r$\n隔离承诺：$\r$\n1. 安装目录、快捷方式、单实例锁与卸载项均完全独立，与现有客户端互不影响；$\r$\n2. 运行时数据独占存放于 D:\MacroData-Win7\<当前用户SID>，绝不读取或修改现有客户端数据；$\r$\n3. 自动更新已关闭，仅用于连接独立测试后端。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE_NAME}"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 ${APP_NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP|MB_OK "${APP_NAME} 仅支持 64 位 (x64) Windows 7 SP1 及以上操作系统。"
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin7}
    MessageBox MB_ICONSTOP|MB_OK "${APP_NAME} 要求 Windows 7 Service Pack 1 (NT 6.1) 及以上版本。"
    Abort
  ${EndIf}
FunctionEnd

Section "${APP_NAME} 主程序 (必选)" SecCore
  SectionIn RO
  SetOutPath "$INSTDIR"

  File "${STAGE_DIR}\${EXE_NAME}"
  File "${STAGE_DIR}\WebView2Loader.dll"
  File "${STAGE_DIR}\deps-lock.json"

  WriteRegStr HKCU "Software\${APP_ID}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\${APP_ID}" "Version" "${APP_VERSION}"
  WriteRegDWORD HKCU "Software\${APP_ID}" "AutoUpdateEnabled" 0

  WriteUninstaller "$INSTDIR\Uninstall-MacroWin7Preview.exe"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Macro Win7 Preview PoC"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" "$\"$INSTDIR\Uninstall-MacroWin7Preview.exe$\""
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE_NAME}"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${EXE_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk" "$INSTDIR\Uninstall-MacroWin7Preview.exe"
SectionEnd

Section "创建桌面快捷方式" SecDesktopShortcut
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${EXE_NAME}"
SectionEnd

Section /o "注册测试协议 macro-win7-preview:// (可选)" SecProtocol
  ; Strictly isolated to macro-win7-preview; never registers existing macro://
  WriteRegStr HKCU "${PROTOCOL_KEY}" "" "URL:Macro Win7 Preview Protocol"
  WriteRegStr HKCU "${PROTOCOL_KEY}" "URL Protocol" ""
  WriteRegStr HKCU "${PROTOCOL_KEY}\DefaultIcon" "" "$\"$INSTDIR\${EXE_NAME}$\",0"
  WriteRegStr HKCU "${PROTOCOL_KEY}\shell\open\command" "" "$\"$INSTDIR\${EXE_NAME}$\" $\"%1$\""
SectionEnd

LangString DESC_SecCore ${LANG_SIMPCHINESE} "安装 ${APP_NAME} 独立宿主与 WebView2 109 加载器（不修改系统现有 Macro 客户端）。"
LangString DESC_SecDesktopShortcut ${LANG_SIMPCHINESE} "在当前用户桌面创建独立的「${APP_NAME}」快捷方式。"
LangString DESC_SecProtocol ${LANG_SIMPCHINESE} "仅在当前用户下注册独立的 macro-win7-preview:// 授权回调协议（绝不覆盖现有 macro://）。"

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecCore} $(DESC_SecCore)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktopShortcut} $(DESC_SecDesktopShortcut)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecProtocol} $(DESC_SecProtocol)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Delete "$INSTDIR\${EXE_NAME}"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\deps-lock.json"
  Delete "$INSTDIR\Uninstall-MacroWin7Preview.exe"
  RMDir "$INSTDIR"

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\${APP_ID}"
  DeleteRegKey HKCU "${PROTOCOL_KEY}"
SectionEnd

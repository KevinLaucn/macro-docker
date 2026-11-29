; Macro (Windows 7) - Formal Isolated Windows 7 SP1 x64 NSIS Installer (Simplified Chinese)
Unicode true

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"
!include "x64.nsh"

!define DISPLAY_NAME "Macro (Windows 7)"
!define WINDOW_BRAND "Macro"
!define APP_ID "com.macro.app.win7"
!ifndef APP_VERSION
  !define APP_VERSION "2.5.0"
!endif
!define EXE_NAME "MacroWin7.exe"
!define UNINSTALL_EXE "Uninstall-MacroWin7.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define PROTOCOL_KEY "Software\Classes\macro-win7"
!define WV2_GUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${DISPLAY_NAME}"
OutFile "${OUT_SETUP_PATH}"
InstallDir "$LOCALAPPDATA\Programs\MacroWin7"
InstallDirRegKey HKCU "Software\${APP_ID}" "InstallDir"
RequestExecutionLevel user
BrandingText "${DISPLAY_NAME}"

!ifdef ICON_PATH
  !define MUI_ICON "${ICON_PATH}"
  !define MUI_UNICON "${ICON_PATH}"
!endif

VIProductVersion "2.5.0.0"
VIAddVersionKey /LANG=2052 "ProductName" "${DISPLAY_NAME}"
VIAddVersionKey /LANG=2052 "CompanyName" "Macro"
VIAddVersionKey /LANG=2052 "FileDescription" "${DISPLAY_NAME} 安装程序 (Windows 7 SP1 x64)"
VIAddVersionKey /LANG=2052 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Macro"

!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 ${DISPLAY_NAME}"
!define MUI_WELCOMEPAGE_TEXT "本安装向导将在您的计算机上安装适用于 Windows 7 SP1 x64 的正式版 ${WINDOW_BRAND} 客户端。$\r$\n$\r$\n安装与数据说明：$\r$\n• 程序独立安装于当前用户目录，与 Windows 10+ 版客户端互不影响；$\r$\n• 邮件缓存、登录凭据与配置独立保存于 D:\MacroData-Win7\<用户SID>，仅当前登录账户可访问；$\r$\n• 请确保系统存在可写的 D 盘，并已安装 Microsoft Edge WebView2 Runtime 109 (x64)。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE_NAME}"
!define MUI_FINISHPAGE_RUN_TEXT "启动 ${WINDOW_BRAND}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP|MB_OK "${DISPLAY_NAME} 仅支持 64 位 (x64) 操作系统。"
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin7}
    MessageBox MB_ICONSTOP|MB_OK "${DISPLAY_NAME} 要求 Windows 7 Service Pack 1 (x64) 及以上版本。"
    Abort
  ${EndIf}

  ; Check D:\ drive prerequisite upfront with clear Chinese guidance
  IfFileExists "D:\*.*" drive_ok 0
    MessageBox MB_ICONEXCLAMATION|MB_YESNO "未检测到 D 盘分区。$\r$\n$\r$\n${DISPLAY_NAME} 启动时需要使用可写的 D:\MacroData-Win7 目录存放本地邮件数据。是否仍继续完成程序文件安装？" IDYES drive_ok
    Abort
  drive_ok:

  ; Check WebView2 Runtime 109 prerequisite
  SetRegView 64
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WV2_GUID}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WV2_GUID}" "pv"
  ${EndIf}
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WV2_GUID}" "pv"
  ${EndIf}
  ${If} $0 == ""
    MessageBox MB_ICONINFORMATION|MB_OK "提示：系统当前尚未检测到 Microsoft Edge WebView2 Runtime (109.0.1518.x x64)。$\r$\n$\r$\n安装程序将继续完成客户端部署；首次启动前请先安装微软官方支持 Windows 7 的 WebView2 Runtime 109 (x64)。"
  ${EndIf}
FunctionEnd

Section "主程序与桌面协议" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  File "${STAGE_DIR}\${EXE_NAME}"
  File "${STAGE_DIR}\deps-lock.json"
  !ifdef ICON_PATH
    File /oname=icon.ico "${ICON_PATH}"
  !endif

  WriteRegStr HKCU "Software\${APP_ID}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\${APP_ID}" "Version" "${APP_VERSION}"
  WriteRegDWORD HKCU "Software\${APP_ID}" "AutoUpdateEnabled" 0

  ; Register isolated custom scheme `macro-win7://` (never touches `macro://`)
  WriteRegStr HKCU "${PROTOCOL_KEY}" "" "URL:Macro Windows 7 Protocol"
  WriteRegStr HKCU "${PROTOCOL_KEY}" "URL Protocol" ""
  WriteRegStr HKCU "${PROTOCOL_KEY}\DefaultIcon" "" "$\"$INSTDIR\${EXE_NAME}$\",0"
  WriteRegStr HKCU "${PROTOCOL_KEY}\shell\open\command" "" "$\"$INSTDIR\${EXE_NAME}$\" $\"%1$\""

  WriteUninstaller "$INSTDIR\${UNINSTALL_EXE}"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${DISPLAY_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Macro"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" "$\"$INSTDIR\${UNINSTALL_EXE}$\""
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE_NAME}"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"

  CreateDirectory "$SMPROGRAMS\${DISPLAY_NAME}"
  CreateShortcut "$SMPROGRAMS\${DISPLAY_NAME}\${DISPLAY_NAME}.lnk" "$INSTDIR\${EXE_NAME}"
  CreateShortcut "$SMPROGRAMS\${DISPLAY_NAME}\卸载 ${DISPLAY_NAME}.lnk" "$INSTDIR\${UNINSTALL_EXE}"
  CreateShortcut "$DESKTOP\${DISPLAY_NAME}.lnk" "$INSTDIR\${EXE_NAME}"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\${EXE_NAME}"
  Delete "$INSTDIR\deps-lock.json"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\${UNINSTALL_EXE}"
  RMDir "$INSTDIR"

  Delete "$DESKTOP\${DISPLAY_NAME}.lnk"
  Delete "$SMPROGRAMS\${DISPLAY_NAME}\${DISPLAY_NAME}.lnk"
  Delete "$SMPROGRAMS\${DISPLAY_NAME}\卸载 ${DISPLAY_NAME}.lnk"
  RMDir "$SMPROGRAMS\${DISPLAY_NAME}"

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\${APP_ID}"
  DeleteRegKey HKCU "${PROTOCOL_KEY}"
SectionEnd

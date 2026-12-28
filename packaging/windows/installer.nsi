; The Windows installer. packaging/cross/inside.sh runs it with:
;   VERSION, NUMBERS (four of them), ARCH, PROGRAM, LICENSES (files to install), TYPES (see types.sh), OUT
;
; Options:  /S         no windows
;           /D=FOLDER  where to, must come last
;           /UPDATE    from the running player: no questions, same choices as last time, then start it again

Unicode true
ManifestDPIAware true
ManifestSupportedOS all
RequestExecutionLevel admin
SetCompressor /SOLID lzma
SetCompressorDictSize 64

!include MUI2.nsh
!include LogicLib.nsh
!include Sections.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

!define SITE "https://github.com/Sir-MmD/topplayer"
!define KEEP "Software\TopPlayer"
!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\TopPlayer"
!define PATHS "Software\Microsoft\Windows\CurrentVersion\App Paths\topplayer.exe"
!define CLASSES "Software\Classes"

Name "TopPlayer"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\TopPlayer"
BrandingText "TopPlayer ${VERSION}"
VIProductVersion "${NUMBERS}"
VIAddVersionKey ProductName "TopPlayer"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "TopPlayer Setup"
VIAddVersionKey LegalCopyright "GPL-3.0-only"

Var update

; Pages

!define MUI_ICON "..\icons\topplayer.ico"
!define MUI_UNICON "..\icons\topplayer.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_LANGDLL_REGISTRY_ROOT HKLM
!define MUI_LANGDLL_REGISTRY_KEY "${KEEP}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "SetupLanguage"

!define MUI_WELCOMEPAGE_TEXT "$(WELCOME)"
!define MUI_PAGE_CUSTOMFUNCTION_PRE skip
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE skip
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!define MUI_PAGE_CUSTOMFUNCTION_PRE skip
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_PRE skip
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION start
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DEFAULTS)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION defaults
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_LINK "$(PAGE)"
!define MUI_FINISHPAGE_LINK_LOCATION "${SITE}"
!define MUI_PAGE_CUSTOMFUNCTION_PRE skip
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_RESERVEFILE_LANGDLL
!include "texts.nsh"

; File types

!macro change_notice
    ; Explorer reads the file types and icons again.
    System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
!macroend

; One ending: offer the player for it, and take it if nobody else has it.
!macro add_type kind text ext
    WriteRegStr HKLM "${CLASSES}\TopPlayer.${ext}" "" "${text} (${ext})"
    WriteRegStr HKLM "${CLASSES}\TopPlayer.${ext}\DefaultIcon" "" "$INSTDIR\topplayer.exe,0"
    WriteRegStr HKLM "${CLASSES}\TopPlayer.${ext}\shell\open" "FriendlyAppName" "TopPlayer"
    WriteRegStr HKLM "${CLASSES}\TopPlayer.${ext}\shell\open\command" "" '"$INSTDIR\topplayer.exe" "%1"'
    WriteRegStr HKLM "${CLASSES}\.${ext}\OpenWithProgids" "TopPlayer.${ext}" ""
    WriteRegStr HKLM "${CLASSES}\Applications\topplayer.exe\SupportedTypes" ".${ext}" ""
    WriteRegStr HKLM "${KEEP}\Capabilities\FileAssociations" ".${ext}" "TopPlayer.${ext}"
    ReadRegStr $0 HKLM "${CLASSES}\.${ext}" ""
    ${If} $0 == ""
        WriteRegStr HKLM "${CLASSES}\.${ext}" "" "TopPlayer.${ext}"
    ${EndIf}
!macroend

!macro drop_type kind text ext
    DeleteRegKey HKLM "${CLASSES}\TopPlayer.${ext}"
    DeleteRegValue HKLM "${CLASSES}\.${ext}\OpenWithProgids" "TopPlayer.${ext}"
    DeleteRegKey /ifempty HKLM "${CLASSES}\.${ext}\OpenWithProgids"
    ReadRegStr $0 HKLM "${CLASSES}\.${ext}" ""
    ${If} $0 == "TopPlayer.${ext}"
        DeleteRegValue HKLM "${CLASSES}\.${ext}" ""
    ${EndIf}
    DeleteRegKey /ifempty HKLM "${CLASSES}\.${ext}"
!macroend

!include "${TYPES}"

; Everything the installer may have put outside its folder.
!macro forget un
Function ${un}forget
    SetShellVarContext all
    Delete "$SMPROGRAMS\TopPlayer.lnk"
    Delete "$DESKTOP\TopPlayer.lnk"
    !insertmacro each_video drop_type ""
    !insertmacro each_music drop_type ""
    !insertmacro each_list drop_type ""
    DeleteRegKey HKLM "${CLASSES}\Directory\shell\TopPlayer"
    DeleteRegKey HKLM "${CLASSES}\Applications\topplayer.exe"
    DeleteRegKey HKLM "${KEEP}\Capabilities"
    DeleteRegValue HKLM "Software\RegisteredApplications" "TopPlayer"
FunctionEnd

; Go on once nobody uses the program file any more.
Function ${un}wait_for_exit
    StrCpy $1 0
    ${Do}
        ${IfNot} ${FileExists} "$INSTDIR\topplayer.exe"
            Return
        ${EndIf}
        ClearErrors
        FileOpen $0 "$INSTDIR\topplayer.exe" a
        ${IfNot} ${Errors}
            FileClose $0
            Return
        ${EndIf}
        ; A player that was just closed needs a moment.
        ${If} $1 < 20
            IntOp $1 $1 + 1
            Sleep 500
        ${ElseIf} ${Silent}
            SetErrorLevel 4
            Quit
        ${ElseIf} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(RUNNING)" IDCANCEL`
            SetErrorLevel 4
            Quit
        ${EndIf}
    ${Loop}
FunctionEnd
!macroend
!insertmacro forget ""
!insertmacro forget "un."

; What to install

Section "TopPlayer" sec_program
    SectionIn RO
    Call wait_for_exit
    ; Start from nothing, so that whatever is no longer wanted goes away.
    Call forget
    SetOutPath "$INSTDIR"
    File "/oname=topplayer.exe" "${PROGRAM}"
    File "/oname=license.txt" "..\..\LICENSE"
    File "/oname=licenses of the parts.txt" "${LICENSES}"
    WriteUninstaller "$INSTDIR\uninstall.exe"

    WriteRegStr HKLM "${KEEP}" "InstallDir" "$INSTDIR"
    WriteRegStr HKLM "${KEEP}" "Version" "${VERSION}"
    !insertmacro MUI_LANGDLL_SAVELANGUAGE
    WriteRegStr HKLM "${PATHS}" "" "$INSTDIR\topplayer.exe"
    WriteRegStr HKLM "${CLASSES}\Applications\topplayer.exe" "FriendlyAppName" "TopPlayer"
    WriteRegStr HKLM "${CLASSES}\Applications\topplayer.exe\shell\open\command" "" '"$INSTDIR\topplayer.exe" "%1"'
    WriteRegStr HKLM "${KEEP}\Capabilities" "ApplicationName" "TopPlayer"
    WriteRegStr HKLM "${KEEP}\Capabilities" "ApplicationDescription" "$(ABOUT)"
    WriteRegStr HKLM "${KEEP}\Capabilities" "ApplicationIcon" "$INSTDIR\topplayer.exe,0"
    WriteRegStr HKLM "Software\RegisteredApplications" "TopPlayer" "${KEEP}\Capabilities"

    WriteRegStr HKLM "${ENTRY}" "DisplayName" "TopPlayer"
    WriteRegStr HKLM "${ENTRY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${ENTRY}" "DisplayIcon" "$INSTDIR\topplayer.exe,0"
    WriteRegStr HKLM "${ENTRY}" "Publisher" "Sir-MmD"
    WriteRegStr HKLM "${ENTRY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKLM "${ENTRY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKLM "${ENTRY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
    WriteRegStr HKLM "${ENTRY}" "URLInfoAbout" "${SITE}"
    WriteRegStr HKLM "${ENTRY}" "URLUpdateInfo" "${SITE}/releases"
    WriteRegDWORD HKLM "${ENTRY}" "NoModify" 1
    WriteRegDWORD HKLM "${ENTRY}" "NoRepair" 1
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${ENTRY}" "EstimatedSize" $0
SectionEnd

SectionGroup /e "$(SHORTCUTS)" sec_shortcuts
    Section "$(STARTMENU)" sec_startmenu
        SetShellVarContext all
        CreateShortcut "$SMPROGRAMS\TopPlayer.lnk" "$INSTDIR\topplayer.exe"
    SectionEnd
    Section "$(DESKTOPLINK)" sec_desktoplink
        SetShellVarContext all
        CreateShortcut "$DESKTOP\TopPlayer.lnk" "$INSTDIR\topplayer.exe"
    SectionEnd
SectionGroupEnd

SectionGroup /e "$(TYPES_GROUP)" sec_types
    Section "$(VIDEOS)" sec_videos
        !insertmacro each_video add_type "$(VIDEO_FILE)"
    SectionEnd
    Section "$(MUSIC)" sec_music
        !insertmacro each_music add_type "$(MUSIC_FILE)"
    SectionEnd
    Section "$(LISTS)" sec_lists
        !insertmacro each_list add_type "$(LIST_FILE)"
    SectionEnd
SectionGroupEnd

Section "$(FOLDERS)" sec_folders
    WriteRegStr HKLM "${CLASSES}\Directory\shell\TopPlayer" "" "$(PLAY_FOLDER)"
    WriteRegStr HKLM "${CLASSES}\Directory\shell\TopPlayer" "Icon" "$INSTDIR\topplayer.exe,0"
    WriteRegStr HKLM "${CLASSES}\Directory\shell\TopPlayer\command" "" '"$INSTDIR\topplayer.exe" "%1"'
SectionEnd

Section -end
    !insertmacro change_notice
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_program} "$(ABOUT)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_shortcuts} "$(SHORTCUTS_HELP)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_startmenu} "$(SHORTCUTS_HELP)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_desktoplink} "$(SHORTCUTS_HELP)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_types} "$(TYPES_HELP)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_videos} "$(TYPES_HELP)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_music} "$(TYPES_HELP)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_lists} "$(TYPES_HELP)"
    !insertmacro MUI_DESCRIPTION_TEXT ${sec_folders} "$(FOLDERS_HELP)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Before the first page

!macro keep_choice section there
    ${If} ${there}
        !insertmacro SelectSection ${section}
    ${Else}
        !insertmacro UnselectSection ${section}
    ${EndIf}
!macroend

!macro keep_type section ext
    ReadRegStr $0 HKLM "${CLASSES}\TopPlayer.${ext}\shell\open\command" ""
    !insertmacro keep_choice ${section} `$0 != ""`
!macroend

Function .onInit
    ${IfNot} ${AtLeastWin10}
        MessageBox MB_OK|MB_ICONSTOP "TopPlayer needs Windows 10 or newer." /SD IDOK
        SetErrorLevel 3
        Quit
    ${EndIf}
    !if "${ARCH}" == "aarch64"
    ${IfNot} ${IsNativeARM64}
        MessageBox MB_OK|MB_ICONSTOP "This TopPlayer is for computers with an ARM64 processor. Please get the file with x86_64 in its name." /SD IDOK
    !else
    ${If} ${IsNativeIA32}
        MessageBox MB_OK|MB_ICONSTOP "TopPlayer needs a 64-bit Windows." /SD IDOK
    !endif
        SetErrorLevel 3
        Quit
    ${EndIf}
    SetRegView 64

    ${GetParameters} $1
    ClearErrors
    ${GetOptions} $1 "/UPDATE" $0
    ${IfNot} ${Errors}
        StrCpy $update 1
        SetAutoClose true
    ${EndIf}
    ${IfNot} ${Silent}
        !insertmacro MUI_LANGDLL_DISPLAY
    ${EndIf}

    ReadRegStr $2 HKLM "${KEEP}" "InstallDir"
    ${If} $2 != ""
    ${AndIf} ${FileExists} "$2\topplayer.exe"
        ; /D wins over the folder of last time.
        ${If} $INSTDIR == "$PROGRAMFILES64\TopPlayer"
            StrCpy $INSTDIR $2
        ${EndIf}
        SetShellVarContext all
        !insertmacro keep_choice ${sec_startmenu} `${FileExists} "$SMPROGRAMS\TopPlayer.lnk"`
        !insertmacro keep_choice ${sec_desktoplink} `${FileExists} "$DESKTOP\TopPlayer.lnk"`
        !insertmacro keep_type ${sec_videos} mkv
        !insertmacro keep_type ${sec_music} mp3
        !insertmacro keep_type ${sec_lists} m3u
        ReadRegStr $0 HKLM "${CLASSES}\Directory\shell\TopPlayer\command" ""
        !insertmacro keep_choice ${sec_folders} `$0 != ""`
    ${EndIf}
FunctionEnd

Function skip
    ${If} $update == 1
        Abort
    ${EndIf}
FunctionEnd

; The installer runs as administrator, and the player should not. Explorer starts it as the person.
Function start
    Exec '"$WINDIR\explorer.exe" "$INSTDIR\topplayer.exe"'
FunctionEnd

; Only the person can choose the default player, in the settings of Windows.
Function defaults
    Exec '"$WINDIR\explorer.exe" "ms-settings:defaultapps?registeredAppMachine=TopPlayer"'
FunctionEnd

Function .onInstSuccess
    ${If} $update == 1
        Call start
    ${EndIf}
FunctionEnd

; Taking it away again

Section "un.TopPlayer" un_program
    SectionIn RO
    Call un.wait_for_exit
    Call un.forget
    Delete "$INSTDIR\topplayer.exe"
    Delete "$INSTDIR\license.txt"
    Delete "$INSTDIR\licenses of the parts.txt"
    Delete "$INSTDIR\uninstall.exe"
    ; Only when nothing else is in it.
    RMDir "$INSTDIR"
    DeleteRegKey HKLM "${PATHS}"
    DeleteRegKey HKLM "${ENTRY}"
    DeleteRegKey HKLM "${KEEP}"
    !insertmacro change_notice
SectionEnd

Section /o "un.$(SETTINGS)" un_settings
    SetShellVarContext current
    RMDir /r "$APPDATA\TopPlayer"
SectionEnd

!insertmacro MUI_UNFUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${un_program} "$(ABOUT)"
    !insertmacro MUI_DESCRIPTION_TEXT ${un_settings} "$(SETTINGS_HELP)"
!insertmacro MUI_UNFUNCTION_DESCRIPTION_END

Function un.onInit
    SetRegView 64
    !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

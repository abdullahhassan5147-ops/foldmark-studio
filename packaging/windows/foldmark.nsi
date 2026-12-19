; Foldmark Studio - Windows installer (NSIS 3, MUI2)
;
; Per-user install, no administrator rights needed:
;   %LOCALAPPDATA%\Programs\Foldmark Studio
; Start Menu shortcuts, registered uninstaller, optional user-PATH entry
; and desktop shortcut. User data (the Foldmark data directory) is never
; touched by install or uninstall.
;
; CI-friendly: every path is relative to this script or overridable with
; -D defines. No absolute machine paths. Note makensis changes into the
; script's directory before resolving paths, so all relative paths below
; (including -D overrides) are relative to packaging/windows/.
; Build from the repository root:
;
;   cargo build --release -p foldmark --target x86_64-pc-windows-gnu
;   mkdir -p dist
;   makensis packaging/windows/foldmark.nsi
;
; Overrides (example):
;   makensis -DVERSION=10.2.2 \
;            -DEXE_PATH=../../target/x86_64-pc-windows-gnu/release/foldmark.exe \
;            -DOUTFILE=../../dist/Foldmark-Studio-10.2.2-Setup.exe \
;            -DESTIMATED_SIZE_KB=4300 \
;            packaging/windows/foldmark.nsi
; VIProductVersion is derived from VERSION ("${VERSION}.0") so the
; installer metadata can never drift from the release version.
;
; Note: EXE_PATH / OUTFILE overrides are relative to packaging/windows/
; (makensis chdirs there), or give absolute paths. The defaults below
; are script-relative, so the plain invocation works from anywhere.
; The output directory must already exist (makensis does not create it).
;
; This installer is UNSIGNED unless a signing step is added after the
; makensis invocation (see packaging/README.md and
; packaging/signing-workflow.example.yml). Windows SmartScreen will
; warn about an unrecognised publisher until the project is signed and
; builds reputation; that is expected, not a build error.

Unicode True
SetCompressor /SOLID lzma
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show

!ifndef VERSION
  !define VERSION "10.2.2"
!endif
!define PRODUCT_NAME "Foldmark Studio"
!define PUBLISHER "Foldmark Studio"
!define ROOT "../.."
!ifndef EXE_PATH
  !define EXE_PATH "${ROOT}/target/x86_64-pc-windows-gnu/release/foldmark.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "${ROOT}/dist/Foldmark-Studio-${VERSION}-Setup.exe"
!endif
; Approximate installed size in KB for Add/Remove Programs.
; The release workflow passes the real figure (-DESTIMATED_SIZE_KB,
; computed from the built foldmark.exe + docs + uninstaller). This
; fallback matches the 10.2.2 exe (~3.95 MB) + README/SUPPORT/LICENSE
; + uninstaller; the old 1500 understated it by more than half.
!ifndef ESTIMATED_SIZE_KB
  !define ESTIMATED_SIZE_KB 4300
!endif

Name "${PRODUCT_NAME} ${VERSION}"
Caption "${PRODUCT_NAME} ${VERSION} Setup"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT_NAME}"
InstallDirRegKey HKCU "Software\${PRODUCT_NAME}" "InstallDir"
BrandingText "${PRODUCT_NAME} ${VERSION} - local-first, no account, no telemetry"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${PRODUCT_NAME} ${VERSION} Setup"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Abdullah. MIT License."
VIAddVersionKey "OriginalFilename" "Foldmark-Studio-${VERSION}-Setup.exe"

!include "MUI2.nsh"
!include "LogicLib.nsh"

!define MUI_ICON "foldmark.ico"
!define MUI_UNICON "foldmark.ico"
!define MUI_ABORTWARNING
; Finish page: launch the app (daemon + browser) via the installed launcher.
!define MUI_FINISHPAGE_RUN "$INSTDIR\launch-foldmark.cmd"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${PRODUCT_NAME} (opens http://127.0.0.1:8765)"
!define MUI_FINISHPAGE_LINK "Foldmark Studio on GitHub"
!define MUI_FINISHPAGE_LINK_LOCATION "https://github.com/abdullahhassan5147-ops/foldmark-studio"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${ROOT}/LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------------------
Section "${PRODUCT_NAME} (required)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  File "/oname=foldmark.exe" "${EXE_PATH}"
  File "launch-foldmark.cmd"
  File "${ROOT}/README.md"
  File "${ROOT}/SUPPORT.md"
  File "${ROOT}/LICENSE"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\${PRODUCT_NAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\${PRODUCT_NAME}" "Version" "${VERSION}"

  ; Add/Remove Programs entry (per-user).
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "DisplayIcon" "$INSTDIR\foldmark.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "NoRepair" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio" \
    "EstimatedSize" ${ESTIMATED_SIZE_KB}

  ; Start Menu shortcuts.
  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  ; Main entry: start daemon + open the app in the browser.
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" \
    "$INSTDIR\launch-foldmark.cmd" "" "$INSTDIR\foldmark.exe" 0 \
    SW_SHOWNORMAL "" "Start ${PRODUCT_NAME} and open http://127.0.0.1:8765"
  ; Daemon in a console window (Ctrl+C to stop), for people who prefer it.
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME} daemon (console).lnk" \
    "$INSTDIR\foldmark.exe" "serve" "$INSTDIR\foldmark.exe" 0 \
    SW_SHOWNORMAL "" "Run the local daemon; UI at http://127.0.0.1:8765"
  ; CLI help in a console that stays open.
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME} command line.lnk" \
    "$SYSDIR\cmd.exe" '/k ""$INSTDIR\foldmark.exe" help"' "$INSTDIR\foldmark.exe" 0 \
    SW_SHOWNORMAL "" "Foldmark command-line help (index, goal, search, mcp, ...)"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\README.lnk" "$INSTDIR\README.md"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk" \
    "$INSTDIR\Uninstall.exe"
SectionEnd

!ifdef OCR_DIR
; Bundled OCR pack (tesseract eng+urd, hash-verified at runtime by
; Foldmark itself; see documentation/ocr-pack.md). Optional but
; default-on: without it, Windows users with no system tesseract
; get loud ocr_missing instead of image indexing. OCR_DIR is the
; staging tree from tools/build-ocr-pack-windows.sh (contains ocr\),
; relative to packaging/windows/ like every other path here:
;   makensis -DOCR_DIR=../../dist/ocr-pack packaging/windows/foldmark.nsi
; Builds without -DOCR_DIR simply have no OCR component.
Section "OCR pack - English + Urdu, offline (tesseract)" SecOcr
  SetOutPath "$INSTDIR"
  File /r "${OCR_DIR}/ocr"
  DetailPrint "OCR pack installed: image and scanned-PDF text is read locally (eng+urd)."
SectionEnd
!endif

Section "Add foldmark to my PATH (command line)" SecPath
  ; Per-user PATH only; no admin rights involved.
  ReadRegStr $0 HKCU "Environment" "PATH"
  ${If} $0 == ""
    WriteRegExpandStr HKCU "Environment" "PATH" "$INSTDIR"
    SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=5000
  ${Else}
    ; Append only if not already present (case-insensitive substring check).
    Push $0
    Push "$INSTDIR"
    Call StrContains
    Pop $1
    ${If} $1 == ""
      WriteRegExpandStr HKCU "Environment" "PATH" "$0;$INSTDIR"
      SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=5000
    ${EndIf}
  ${EndIf}
  DetailPrint "New terminals can run: foldmark help"
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  CreateShortCut "$DESKTOP\${PRODUCT_NAME}.lnk" \
    "$INSTDIR\launch-foldmark.cmd" "" "$INSTDIR\foldmark.exe" 0 \
    SW_SHOWNORMAL "" "Start ${PRODUCT_NAME} and open http://127.0.0.1:8765"
SectionEnd

LangString DESC_SecMain ${LANG_ENGLISH} \
  "The Foldmark Studio program, Start Menu shortcuts and uninstaller. Installs for your user only - no administrator rights needed."
!ifdef OCR_DIR
LangString DESC_SecOcr ${LANG_ENGLISH} \
  "Local tesseract OCR with English and Urdu data, so images and scanned PDFs are indexed without installing anything else. Hash-verified by Foldmark before use; nothing is uploaded."
!endif
LangString DESC_SecPath ${LANG_ENGLISH} \
  "Adds the install folder to your user PATH so 'foldmark' works in any new terminal. Removed again on uninstall."
LangString DESC_SecDesktop ${LANG_ENGLISH} \
  "Put a Foldmark Studio shortcut on the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_SecMain)
!ifdef OCR_DIR
  !insertmacro MUI_DESCRIPTION_TEXT ${SecOcr} $(DESC_SecOcr)
!endif
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} $(DESC_SecPath)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_SecDesktop)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ---------------------------------------------------------------------------
Section "Uninstall"
  ; Remove our PATH entry if present.
  ReadRegStr $0 HKCU "Environment" "PATH"
  ${If} $0 != ""
    Push $0
    Push ";$INSTDIR"
    Push ""
    Call un.StrReplace
    Pop $0
    Push $0
    Push "$INSTDIR;"
    Push ""
    Call un.StrReplace
    Pop $0
    ${If} $0 == "$INSTDIR"
      StrCpy $0 ""
    ${EndIf}
    ${If} $0 == ""
      DeleteRegValue HKCU "Environment" "PATH"
    ${Else}
      WriteRegExpandStr HKCU "Environment" "PATH" $0
    ${EndIf}
    SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=5000
  ${EndIf}

  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME} daemon (console).lnk"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME} command line.lnk"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\README.lnk"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\Uninstall ${PRODUCT_NAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"

  ; OCR pack (present only if the OCR component was installed;
  ; deleting absent files is a no-op).
  Delete "$INSTDIR\ocr\tesseract.exe"
  Delete "$INSTDIR\ocr\ocr-pack.json"
  Delete "$INSTDIR\ocr\tessdata\eng.traineddata"
  Delete "$INSTDIR\ocr\tessdata\urd.traineddata"
  RMDir "$INSTDIR\ocr\tessdata"
  Delete "$INSTDIR\ocr\licenses\tesseract-LICENSE.txt"
  Delete "$INSTDIR\ocr\licenses\tessdata-LICENSE.txt"
  Delete "$INSTDIR\ocr\licenses\leptonica-license.txt"
  Delete "$INSTDIR\ocr\licenses\zlib-LICENSE.txt"
  Delete "$INSTDIR\ocr\licenses\libpng-LICENSE.txt"
  Delete "$INSTDIR\ocr\licenses\libjpeg-turbo-LICENSE.md"
  RMDir "$INSTDIR\ocr\licenses"
  RMDir "$INSTDIR\ocr"

  Delete "$INSTDIR\foldmark.exe"
  Delete "$INSTDIR\launch-foldmark.cmd"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\SUPPORT.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoldmarkStudio"
  DeleteRegKey HKCU "Software\${PRODUCT_NAME}"

  DetailPrint "Your Foldmark data directory was left untouched."
SectionEnd

; ---------------------------------------------------------------------------
; Small string helpers (installer + uninstaller variants).
; StrContains: push haystack, push needle, call, pop result
;   (result = needle if found case-insensitively, else "")
; StrReplace: push string, push search, push replace, call, pop result
!macro StrContainsMacro un
Function ${un}StrContains
  Exch $R1 ; needle
  Exch
  Exch $R2 ; haystack
  Push $R3
  Push $R4
  Push $R5
  StrLen $R3 $R1
  StrCpy $R4 0
  ${Do}
    StrCpy $R5 $R2 $R3 $R4
    ${If} $R5 == ""
      StrCpy $R1 ""
      ${Break}
    ${EndIf}
    ${If} $R5 == $R1
      ${Break}
    ${EndIf}
    IntOp $R4 $R4 + 1
  ${Loop}
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Exch $R1
FunctionEnd
!macroend
!insertmacro StrContainsMacro ""

!macro StrReplaceMacro un
Function ${un}StrReplace
  Exch $R1 ; replace
  Exch
  Exch $R2 ; search
  Exch 2
  Exch $R3 ; string
  Push $R4
  Push $R5
  Push $R6
  Push $R7
  StrLen $R4 $R2
  StrCpy $R5 0
  StrCpy $R6 ""
  ${Do}
    StrCpy $R7 $R3 $R4 $R5
    ${If} $R7 == ""
      ; append the rest and finish
      StrCpy $R7 $R3 "" $R5
      StrCpy $R6 "$R6$R7"
      ${Break}
    ${EndIf}
    ${If} $R7 == $R2
      StrCpy $R6 "$R6$R1"
      IntOp $R5 $R5 + $R4
    ${Else}
      StrCpy $R7 $R3 1 $R5
      StrCpy $R6 "$R6$R7"
      IntOp $R5 $R5 + 1
    ${EndIf}
  ${Loop}
  Pop $R7
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Exch $R6
FunctionEnd
!macroend
!insertmacro StrReplaceMacro "un."

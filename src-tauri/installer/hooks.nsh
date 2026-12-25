; What the installer of Tauri leaves to each application. The template that includes this is
; crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi of the Tauri repository.

; The GPL is no contract: it lets anybody run the program without accepting anything.
!define MUI_LICENSEPAGE_TEXT_BOTTOM "This is free software. You may use it without accepting this license, which gives you the right to study, share and change it."
!define MUI_LICENSEPAGE_BUTTON "$(^NextBtn)"

; Made while the interface is built. It is not in `bundle > resources` because
; Cargo would then ask for it in every build, also where nothing is installed.
!define LICENSES_OF_OTHERS "THIRD-PARTY-LICENSES.txt"

!macro NSIS_HOOK_POSTINSTALL
  File "/oname=$INSTDIR\${LICENSES_OF_OTHERS}" "${TAURIDIR}\..\web\dist\third-party-licenses.txt"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\${LICENSES_OF_OTHERS}"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; The folder of the installation and the language of the installer. Tauri leaves them behind
  ; unless the data goes too, and nothing reads them once the application is gone.
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
  ${EndIf}
!macroend

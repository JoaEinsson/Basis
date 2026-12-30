; Offer Basis in Explorer without changing extension defaults or UserChoice.
!define BASIS_AUDIO_KEY "Software\Classes\Basis.Audio"

!macro BasisAudioExtension ACTION EXT
  !if "${ACTION}" == "add"
    WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "Basis.Audio" ""
  !else
    DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "Basis.Audio"
  !endif
!macroend

!macro BasisAudioExtensions ACTION
  !insertmacro BasisAudioExtension ${ACTION} mp3
  !insertmacro BasisAudioExtension ${ACTION} flac
  !insertmacro BasisAudioExtension ${ACTION} m4a
  !insertmacro BasisAudioExtension ${ACTION} aac
  !insertmacro BasisAudioExtension ${ACTION} ogg
  !insertmacro BasisAudioExtension ${ACTION} oga
  !insertmacro BasisAudioExtension ${ACTION} opus
  !insertmacro BasisAudioExtension ${ACTION} wav
  !insertmacro BasisAudioExtension ${ACTION} aif
  !insertmacro BasisAudioExtension ${ACTION} aiff
  !insertmacro BasisAudioExtension ${ACTION} wv
  !insertmacro BasisAudioExtension ${ACTION} ape
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $0
  Push $1
  ; Claim a new key or migrate a registration owned by an earlier Basis build.
  System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "${BASIS_AUDIO_KEY}", i 0, i 0x20019, *p .r1) i .r0'
  ${If} $0 == 0
    System::Call 'advapi32::RegCloseKey(p r1)'
    ReadRegStr $0 HKCU "${BASIS_AUDIO_KEY}" "BasisManaged"
    StrCmp $0 "${BUNDLEID}" basis_register_audio basis_skip_audio
  ${ElseIf} $0 != 2
    Goto basis_skip_audio
  ${EndIf}
  basis_register_audio:
    ClearErrors
    WriteRegStr HKCU "${BASIS_AUDIO_KEY}" "BasisManaged" "${BUNDLEID}"
    WriteRegStr HKCU "${BASIS_AUDIO_KEY}" "" "Basis audio file"
    WriteRegStr HKCU "${BASIS_AUDIO_KEY}\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --open "%1"'
    WriteRegStr HKCU "${BASIS_AUDIO_KEY}\DefaultIcon" "" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
    IfErrors basis_skip_audio
    !insertmacro BasisAudioExtensions add
  basis_skip_audio:
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Push $0
  ReadRegStr $0 HKCU "${BASIS_AUDIO_KEY}" "BasisManaged"
  ${If} $0 == "${BUNDLEID}"
    ReadRegStr $0 HKCU "${BASIS_AUDIO_KEY}\shell\open\command" ""
    ${If} $0 == '"$INSTDIR\${MAINBINARYNAME}.exe" --open "%1"'
      !insertmacro BasisAudioExtensions remove
      DeleteRegKey HKCU "${BASIS_AUDIO_KEY}"
    ${EndIf}
  ${EndIf}
  Pop $0
!macroend

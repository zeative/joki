!macro NSIS_HOOK_PREUNINSTALL
  ; Shell commands run inside a fence, which has a line in the access lists of the user's folders.
  ExecWait '"$INSTDIR\joki.exe" --forget-shell'
!macroend

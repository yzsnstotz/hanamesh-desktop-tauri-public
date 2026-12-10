LangString HanaMeshPrivacyTitle ${LANG_ENGLISH} "Privacy policy"
LangString HanaMeshPrivacySubtitle ${LANG_ENGLISH} "Review how the HanaMesh desktop client uses data."
LangString HanaMeshPrivacyData ${LANG_ENGLISH} "The client contacts HanaMesh services for features such as account linking, the plugin catalog and usage records. Plugins and model providers may contact their own services when you use them. Review the policy for what is shared and the available controls."
LangString HanaMeshPrivacyLink ${LANG_ENGLISH} "Read the full HanaMesh privacy policy"
!ifdef LANG_SIMPCHINESE
LangString HanaMeshPrivacyTitle ${LANG_SIMPCHINESE} "隐私政策"
LangString HanaMeshPrivacySubtitle ${LANG_SIMPCHINESE} "了解 HanaMesh 桌面客户端如何使用数据。"
LangString HanaMeshPrivacyData ${LANG_SIMPCHINESE} "客户端会连接 HanaMesh 服务，以支持账号绑定、插件目录和使用记录等功能。使用插件或模型时，它们也可能连接自己的服务。请查阅隐私政策，了解数据共享和可用的控制方式。"
LangString HanaMeshPrivacyLink ${LANG_SIMPCHINESE} "查看完整 HanaMesh 隐私政策"
!endif

Function HanaMeshPrivacyPage
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Abort
  ${EndIf}
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "$(HanaMeshPrivacyTitle)" "$(HanaMeshPrivacySubtitle)"
  ${NSD_CreateLabel} 0 0 100% 56u "$(HanaMeshPrivacyData)"
  Pop $0
  ${NSD_CreateLink} 0 64u 100% 16u "$(HanaMeshPrivacyLink)"
  Pop $0
  ${NSD_OnClick} $0 HanaMeshOpenPrivacyPolicy
  nsDialogs::Show
FunctionEnd

Function HanaMeshOpenPrivacyPolicy
  Pop $0
  ExecShell "open" "https://market.hanamesh.com/privacy"
FunctionEnd

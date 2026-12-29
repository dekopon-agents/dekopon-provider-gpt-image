// The mapped artist may prompt this agent in Slack DMs through the gateway.
@id("artist-may-prompt-chat-image-studio")
permit(principal == Dekopon::Principal::"artist",
       action == Dekopon::Action::"agent.prompt",
       resource == Dekopon::Agent::"chat-image-studio")
when { context.via == "dekopon-gatewayd"
    && context has transport && context.transport == "workspace-slack"
    && context has conversation && context.conversation.kind == "directMessage" };

// The broker selects the default credential for authorized calls.
@id("chat-image-studio-generate-for-artist")
permit(principal == Dekopon::Principal::"artist",
       action == Dekopon::Action::"gpt-image.generate",
       resource == Dekopon::Provider::"gpt-image")
when { context.agent == "chat-image-studio"
    && context.via == "dekopon-gatewayd" };

@id("chat-image-studio-edit-for-artist")
permit(principal == Dekopon::Principal::"artist",
       action == Dekopon::Action::"gpt-image.edit",
       resource == Dekopon::Provider::"gpt-image")
when { context.agent == "chat-image-studio"
    && context.via == "dekopon-gatewayd" };

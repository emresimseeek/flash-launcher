# Setting up Flash for Notion

## Sign in

1. Click **Sign In…** in Flash's plugin settings and choose the workspace pages Flash may use (selecting a parent page also grants access to its child pages).
2. Notion's sign-in goes through Flash's stateless server, which adds Flash's app key and keeps nothing.
3. With sign-in, leaving **Page for New Pages** empty creates a private page at the workspace level.
4. Click **Sign Out** in Flash's plugin settings to remove stored tokens from your system's secure store (Keychain on macOS, Credential Manager on Windows), or remove Flash from Notion at `https://www.notion.so/my-integrations`.

## Or paste a token

If you prefer not to sign in, Flash falls back to a pasted token when you are signed out:

1. Open Notion's Developer portal (`https://www.notion.so/profile/integrations`) and create a **Personal access token** (recommended) with the **Notion API** capability, or an **Internal integration**.
2. Copy the token once shown and paste it into **Or paste a Notion token** in Flash's settings.
3. Optional: paste a Notion page URL or ID into **Page for New Pages** if you want new pages placed inside a specific page (required for internal integration tokens, which can only access pages manually shared with the integration via **Add connections**).

## Notes

- On Notion's Free plan, only workspace owners can create personal access tokens, and personal tokens have configurable expirations (7 days to 1 year).
- If your workspace policy restricts personal access tokens, use an internal connection token and share the target pages with it.
- Flash keeps credentials in your system's secure store and sends the active credential only in the `Authorization` header to `api.notion.com`.

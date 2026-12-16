# Your account

Everything about you as a person lives in **Account settings**: your name, how you sign in, where you are signed in,
and the tokens that let scripts act for you. It is separate from the settings of a workspace or a project.

Open it from your avatar in the top bar → **Settings**. The left side has two groups:

| Group        | Sections                                                     |
| ------------ | ------------------------------------------------------------ |
| **Account**  | **Overview**, **Profile**, **Appearance**, **Notifications** |
| **Security** | **Sign-in and security**, **Sessions**, **API tokens**       |

The same avatar menu has **Sign out**, and **Service portal** for the [service desks](/service-desk) you may ask for help.

## Overview

**Overview** shows your account at a glance: whether two-factor authentication is on, how many passkeys, devices and
API tokens you have, and the workspaces you are a member of. It points out what could be better protected, for
example **Turn on two-factor: a password alone is rarely enough.**

## Profile

**Profile** holds your **First name** and **Last name**, as other people see them, and shows your e-mail address.
Change the names and choose **Save**.

### Your data and deleting your account

- **Your data → Download my data** gives you everything stored about you as one JSON file: account, sign-ins, memberships and what you created and wrote. Secrets and keys are left out.
- **Danger zone → Delete account** removes your access and personal data after you enter your password. If you are the only owner of a project that has other members, it is blocked: transfer or delete that project first.

What stays after deletion (your issues and comments in shared projects, shown as "Deleted user") and what the
administrators can do is described in [Privacy](/privacy).

## Appearance

**Appearance** sets the **Language** of the app and the **Theme**: **Light**, **Dark** or **Same as device**. Both are
kept in this browser, not on your account, so set them again on another browser.

## Notifications

How you hear about changes, in the app, by e-mail and in Slack, is described in [Notifications](/notifications).

## Sign-in and security

### Password

Enter your **Current password** and a **New password**, then **Change password**. A password has at least 12
characters, is not a common password and is not your name or e-mail address. Changing it signs out all your other
devices. If you forgot it, use the link on the sign-in page.

### Two-factor authentication

Two-factor authentication asks for a code from an authenticator app in addition to your password. The panel shows
only if your administrator has made it available (it needs `WORK_ENCRYPTION_KEY`, see [Configuration](/CONFIGURATION)).

1. Choose **Set up two-factor authentication** and enter your password.
2. Scan the QR code with your authenticator app. If you cannot scan it, enter the shown key by hand.
3. Enter the 6-digit code and choose **Turn on**.
4. Save the **recovery codes** now. They are shown only once, and each works once if you lose your authenticator.

**Turn off** needs your password and a current code or a recovery code. You can create **New recovery codes**; this
replaces all existing ones.

### Passkeys

A passkey lets you sign in with a fingerprint, your face or a security key instead of a password. Choose **Add a
passkey**, give it a **Name** such as _Laptop_ or _Phone_, enter your password and confirm with your device. The list
shows when each passkey was added and last used. **Remove passkey** deletes one. You can have 10 passkeys at most.

### Single sign-on

If your administrator has connected sign-in providers, **Single sign-on** lists them: **Google**, **GitHub**,
**Microsoft**, **Slack** or your company account (SAML), each as **Connected** or **Not connected**. **Connect** links
the provider to your account so you can sign in with it; **Disconnect** removes the link. You cannot remove your only
way to sign in: set a password first. Administrators set providers up in [Configuration](/CONFIGURATION).

## Sessions

**Sessions** lists every place you are signed in, with the browser, when you signed in and when you were last active.
Your current one is marked **this device**. **Sign out this session** ends one; **Sign out everywhere else** ends all
others. End any session you do not recognise, and change your password if you think someone else used it.

## API tokens

Personal tokens let scripts and integrations call the API as you, with your permissions.

1. Choose **Create API token** and give it a **Name**, for example _CI pipeline_.
2. Choose the **Permissions**: **Read only** or **Read and write**.
3. Choose **Expires after**: 30, 90 or 365 days, or **Never expires**.
4. Copy the token at once. It is shown only once and cannot be retrieved later.

The list shows each token's start, when it was **Last used**, its expiry and its permissions. **Revoke** stops it
immediately. The page links to the API reference; how to use tokens is in [Using the API](/api).

Below the tokens, **MCP server for AI agents** shows the address and the setup for letting an AI agent such as Claude
Code work with your issues. The agent signs in with one of your tokens and can do what that token may do. Give an
agent that should only look a **Read only** token.

Next: [Notifications](/notifications), [People and access](/access), [Using the API](/api).

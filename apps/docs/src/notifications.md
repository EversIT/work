# Notifications

work tells you when something happens that concerns you: someone mentions you, assigns you an issue or comments on
an issue you follow. You hear about it in the app, optionally by e-mail and, if you connect it, in Slack. You decide
which of these channels you use.

- The **bell** in the top bar opens your notifications. A red badge counts the unread ones.
- What you receive is set under your avatar → **Settings** → **Notifications** (the page is called _Account settings_).

## What notifies you

| Kind          | You are told when                             | Shown in settings as |
| ------------- | --------------------------------------------- | -------------------- |
| Mention       | Someone mentions you with **@** in a comment. | **Mentions**         |
| Assignment    | Someone assigns you an issue.                 | **Assigned to me**   |
| Removal       | Someone takes you off an issue.               | **Removed from me**  |
| Comment       | Someone comments on an issue you follow.      | **Comments**         |
| Status change | An issue you follow moves to another status.  | **Status changes**   |

The e-mail list in your settings also offers **Issues I follow**, **Automations** and **Announcements**. work does not
send these kinds yet, so ticking them changes nothing today.

You are never notified about your own actions. You are only told about issues you can still see: if you lose access
to a project, its notifications stop. Mentions in a comment on a wiki page work the same way, and only reach people
who can read the page. Alerts of [operations](/operations) notify the people concerned; their notifications open the alert or incident.

### Mentions

Type **@** in a comment and choose a person. They get a notification even if they do not follow the issue. If the person also follows the issue, they get the mention and not a second notification for the
same comment.

### Watching

Open an issue and choose **Watch**; **Stop watching** ends it. A person who watches an issue is told about new
comments and status changes on it. Nothing makes you watch an issue except your own choice.

## The notifications page

The bell opens **Notifications**: a list of the latest notifications with how long ago they happened. Unread ones are
in bold with a dot. Choosing one marks it as read and opens the issue (or the alert or incident). **Mark all as read**
clears the list at once.

New notifications also appear as a short message at the edge of the screen while you work, and the bell updates
without reloading the page.

If the instance has AI features switched on (see [AI features](/ai)), a **Catch me up** box above the list groups your
unread notifications by issue, the most important first, with **Open** and **Mark read** for each group.

## Choosing what you get

Under **Notifications** in your account settings:

- **In-app notifications** is on by default. In the app you receive every kind.
- **Email notifications** is off until you switch it on. Then **Send by email for** lists the kinds above as check boxes. Only what you tick arrives by e-mail. After you switch it on, **Mentions** and **Assigned to me** are ticked.

Each e-mail is a short message with a link **Open in work**.

## Slack

If your administrator has set up the Slack connection, a **Slack** panel appears below. If you do not see it, Slack is
not available on your instance.

1. Choose **Connect Slack**. Slack asks you to allow work, then returns you to work.
2. Switch on **Notify me in Slack**.
3. Choose where messages go: **Send direct messages** sends them to you in Slack, and **Channel** posts them in a channel you choose. You can use both.
4. **Disconnect** removes the connection.

Slack receives mentions, assignments, comments and status changes of issues, each with a link to the issue. The other
kinds stay in the app and in e-mail.

## What administrators must set up

- **E-mail:** without outgoing mail (`WORK_SMTP_*`) no e-mail is sent, and the e-mail switch has no effect.
- **Slack:** the Slack app of the instance (`WORK_SLACK_CLIENT_ID` and `WORK_SLACK_CLIENT_SECRET`), and `WORK_ENCRYPTION_KEY`, which keeps the stored Slack token safe.
- **Retention:** notifications are deleted after a time the administrator sets.

All of these are in [Configuration](/CONFIGURATION); what is kept for how long is in [Privacy](/privacy).

Next: [Account](/account), [Automations](/automations), [Issues](/issues).

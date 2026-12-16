# Service desks

A service desk is a project that takes requests from people outside the team: colleagues who need IT help, customers
with a question. They raise a request in a **portal** or send an e-mail; the team, the **agents**, works on it as an
ordinary issue on a board, and the person who asked hears back by e-mail and in the portal.

- **Agents** are the members of the desk's project (role **Member** or higher). They see and work every request.
- **Customers** are the people who ask. They only ever see their own requests, never the board.

Customers open the portal from their avatar in the top bar → **Service portal**. Agents set a desk up in
**Project settings → Service desk**, a section that only service desks have.

## Creating a desk

Create a project as usual with **Create project** and choose the template **Service desk (requests by portal and
e-mail)**. The template is fixed once the project exists, and shows as **Service desk** in **Project settings →
Details**. Add your agents under **Project settings → Access**, see [People and access](/access).

## Settings

Everyone in the project can look at **Project settings → Service desk**; project admins change it.

### Portal

- **Open portal** shows the desk as customers see it.
- **Who can use the portal** has two choices. **Everyone signed in**: every user of this instance can raise requests. **Customers only**: only users with the customer role on this desk can.
- **Introduction** is shown at the top of the portal page of the desk, for example what the desk helps with.

### Customers

Under **Customers**, **Add a customer by e-mail** gives the customer role to an existing account; **Remove customer
role** takes it away. The role only matters when the portal is set to **Customers only**. The person needs an account on the instance already.

### E-mail

Every e-mail to the desk opens a request. A reply that keeps the key in the subject, for example `[IT-12]`, becomes a
comment on that request.

| Setting                       | What it does                                                                                                                          |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| **Address of this desk**      | The part before the @ of the desk's own address, on the mail domain of the instance. **Receives requests at** shows the full address. |
| **Accept e-mail from anyone** | Off: only e-mail from users who may use the portal (customers and agents) opens requests; everything else is ignored.                 |
| **Your own mail server**      | **Connect mailbox** reads a mailbox of your own mail server over IMAP. Every unread e-mail in it becomes a request.                   |

For a mailbox you enter the **E-mail address**, **IMAP server**, **Port**, **User name**, **Password** and
**Folder**. The connection is tried before it is saved and the password is stored encrypted. The mailbox is checked
once a minute; **Read this mailbox** pauses it and **Disconnect mailbox** removes it.

Administrators of the instance provide the own addresses: `WORK_SERVICEDESK_MAIL_DOMAIN` and the
`WORK_SERVICEDESK_IMAP_*` mailbox. Connecting a mailbox needs `WORK_ENCRYPTION_KEY`. Without the domain the desk has
no address of its own until you connect a mailbox. To send mail to customers, the instance also needs SMTP; without
it the settings warn that reporters will not be told about replies or status changes. All of these are in
[Configuration](/CONFIGURATION).

Automatic mail (out-of-office replies, bounces, mailing lists) and mail sent by the instance itself is ignored, the
same mail is never read twice, and one sender can open 20 requests per hour at most. A quoted earlier message is cut
from a reply.

## What a customer sees

The **Service portal** lists the **Service desks** open to the customer and **My requests**. A desk shows its
introduction, the address to write to (**Or write to** the address, if the desk has one) and the form **Raise a
request**:

1. Enter a **Summary**: in a few words, what do you need?
2. Add a **Description**: what happened, since when, what you tried.
3. Choose **Send request**. The request gets a key, and the customer receives a confirmation by e-mail.

![The service portal as a customer sees it](/screenshots/servicedesk-portal.png)

Customers sign in to work like everyone else (the portal is not open to anonymous visitors), or write an e-mail.
A person without an account can send e-mail if **Accept e-mail from anyone** is on; the answers then reach them by
e-mail only.

A request opens in the portal with its **Description** and the **Conversation**: the customer's own comments, shown
as **Customer**, and the replies of the team, shown as **Support**. The customer can **Add a comment** at any time,
also after the request is resolved. Internal notes are never shown.

The customer is e-mailed when an agent replies publicly and on every change of status. The subject carries the key
in brackets, so answering the mail adds a comment to the request.

## How agents work on requests

A request is an ordinary issue on the desk's board in its first status, so everything in [Issues](/issues) applies:
the board and its statuses are the queue, and agents assign, label, link and move requests like any issue. The
**Reporter** panel on the issue shows who asked, whether by **Portal** or **E-mail**, with a link to their address.
If the reporter has no account it says so: answers reach them by e-mail. **View as the customer sees it** opens the
portal page of the request.

![The agent's view of a request](/screenshots/servicedesk-agent.png)

When you write a comment on a request, a switch above the editor chooses the kind:

| Kind                  | Who sees it                                                                                                  |
| --------------------- | ------------------------------------------------------------------------------------------------------------ |
| **Internal note**     | The team only. It carries the label **Internal**.                                                            |
| **Reply to customer** | The customer too, by e-mail and in the portal. Labelled **Shared with customer**. The button reads **Send**. |

Comments of customers are labelled **Customer**. Changing a status tells the customer, so move a request deliberately.
A mail from an agent that names the request's key in the subject is also taken in as a public reply.

Agents see the desks they work on in the portal too, marked **Agent**; in a request there, **Open in board** leads to
the issue.

## Connecting a desk to automations

A desk is a project, so its issues are covered by the rules in **Project settings → Automation** and by workspace
rules. A new request is an issue that was just created, so a rule with the trigger **Issue created** runs for it, for
example to assign the person on duty. See [Automations](/automations).

There are no request types and no service level agreements (SLAs); statuses, fields and issue types are those of the
project.

Next: [Automations](/automations), [Issues](/issues), [People and access](/access).

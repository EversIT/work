---
layout: home
hero:
  name: work
  text: Work management you host yourself
  tagline: Boards, backlog and sprints, a wiki, service desks and asset management. On your own server, running in ten minutes.
  image:
    src: /logo.svg
    alt: work
  actions:
    - theme: brand
      text: Get started
      link: /getting-started
    - theme: alt
      text: Install in 10 minutes
      link: /install
    - theme: alt
      text: GitHub
      link: https://github.com/EversIT/work
features:
  - icon: 🗂️
    title: Boards, backlog and sprints
    details: Kanban or Scrum projects with drag and drop, list, table, calendar and timeline views.
    link: /queries
    linkText: Search with queries
  - icon: 🔒
    title: Secure by default
    details: Passkeys, authenticator codes, SSO (OIDC and SAML), lock-out, revocable sessions and no default secrets.
    link: /SECURITY-MODEL
    linkText: Security model
  - icon: 🐳
    title: Docker or Kubernetes
    details: Two small images and PostgreSQL. One compose file, or a Helm chart for several replicas. Migrations run on start, backups run daily.
    link: /install
    linkText: Install
  - icon: 📖
    title: Wiki
    details: Spaces and page trees, edited by several people at once, with inline comments and restrictions.
    link: /wiki
    linkText: Wiki
  - icon: 🖥️
    title: Assets and operations
    details: A database for servers, services and devices, plus alerts, incidents and on-call schedules.
    link: /asset-management
    linkText: Assets
  - icon: 🔌
    title: Open API and AI
    details: Everything the UI does is a documented REST call. An optional AI assistant runs on your own hardware.
    link: /api
    linkText: Using the API
  - icon: 🎧
    title: Service desks
    details: A portal for customers, requests by e-mail, queues for agents and a link to the work behind each request.
    link: /service-desk
    linkText: Service desks
  - icon: ⚙️
    title: Automations
    details: 'When something happens, do something: set a field, comment, send an e-mail, call a webhook. On dates too.'
    link: /automations
    linkText: Automations
  - icon: 🧩
    title: Apps and a marketplace
    details: Extend work with signed apps from repositories you trust. Each one gets only the permissions you approve.
    link: /apps
    linkText: Apps
---

<div class="home-more">

## Running in three steps

<p class="lead">All you need is a Linux server with Docker. The <a href="./install">install guide</a> walks through each step and generates your <code>.env</code>.</p>

<div class="home-steps">
<div class="home-step">

### Get the compose file

```sh
mkdir work && cd work
curl -fsSLO https://raw.githubusercontent.com/EversIT/work/main/packages/deploy/docker-compose.yml
```

</div>
<div class="home-step">

### Create `.env`

Your address and fresh secrets: the [generator](/install#step-2-create-env) writes the file for you.

</div>
<div class="home-step">

### Start and sign in

```sh
docker compose up -d
```

The first account becomes the administrator.

</div>
</div>

## A look inside

<div class="home-gallery">
<figure>

![A Scrum board with columns and cards](/screenshots/board.png)

<figcaption>Boards with drag and drop, swimlanes and quick filters</figcaption>
</figure>
<figure>

![An issue with description, comments and fields](/screenshots/issue.png)

<figcaption>Issues with rich text, comments, links and history</figcaption>
</figure>
<figure>

![The backlog with sprints](/screenshots/backlog.png)

<figcaption>Backlog and sprint planning</figcaption>
</figure>
<figure>

![The service desk portal](/screenshots/servicedesk-portal.png)

<figcaption>Service desks with a portal for customers</figcaption>
</figure>
</div>

<div class="home-cta">
  <p>Ready to try it on your own server?</p>
  <a href="./install">Install with Docker</a>
</div>

</div>

# Operations

Operations (as in Jira Service Management, formerly Opsgenie) is part of every workspace: **Alerts**,
**Incidents** and **On-call** in the workspace's sidebar, and **Operations settings** for its admins.

- **Teams** group the people who look after something.
- **On-call schedules** hand over in turns (daily, weekly or any length); several rotations are on call side by
  side, and an **override** lets someone take over for a while.
- **Escalation policies** say who is told when an alert stays unanswered: step by step after a delay (a person,
  whoever is on call in a schedule, or a team), repeated if nobody acknowledges.
- **Alerts** come from monitoring tools or are raised by hand. A repeat of an open alert with the same alias only
  counts up. People are told in the app, by e-mail and on Slack (their notification settings apply). Acknowledge,
  close, snooze, add notes, assign an owner.
- **Incidents** gather alerts, keep stakeholders informed with updates, link an issue for the follow-up work, and
  end with a post-incident review written as a wiki page.

## Connecting monitoring tools

Create an **integration** in Operations settings. It gets an API key (shown once) and decides the team, the
escalation policy and the default priority of its alerts. The API speaks Opsgenie's Alert API, so tools with an
Opsgenie integration work as they are: point their API URL at `https://<your instance>/api/v1/ops/`.

Prometheus Alertmanager:

```yaml
receivers:
  - name: work
    opsgenie_configs:
      - api_key: <API key>
        api_url: https://work.example.com/api/v1/ops/
```

Grafana: a contact point of type **Opsgenie** with the API URL `https://work.example.com/api/v1/ops/v2/alerts`.

Anything else:

```sh
curl -X POST https://work.example.com/api/v1/ops/v2/alerts \
  -H "Authorization: GenieKey $WORK_OPS_KEY" -H 'Content-Type: application/json' \
  -d '{"message":"Disk full on db-1","alias":"disk-db-1","priority":"P2"}'
# resolved
curl -X POST "https://work.example.com/api/v1/ops/v2/alerts/disk-db-1/close?identifierType=alias" \
  -H "Authorization: GenieKey $WORK_OPS_KEY" -H 'Content-Type: application/json' -d '{}'
```

With a service desk mail domain configured (see [Configuration](/CONFIGURATION#service-desks)), an integration can
also take alerts by e-mail: the subject becomes the alert, repeats of the same subject count up.

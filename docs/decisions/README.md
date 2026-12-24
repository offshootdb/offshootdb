# Decision files

A decision file records what was chosen, why, and who chose it.

## Files

- One file per slice, named after the slice: `docs/decisions/M05-S4.md`.
- This README explains the format. Slices do not edit it.

## Format

Start with the slice id and title. Give each topic its own `##` section, with
these `###` headings:

- `Decision`: what was chosen.
- `Reason`: why. If nobody gave a reason, say so.
- `Rejected`: what else was considered, or "None recorded".
- `Source`: the paper, document or input the idea or value came from.
- `Decided by`: who made the choice.
- `Date`: when.

An owner sign-off uses the same headings, plus the owner's GitHub login under
`Decided by`. A last `## Open` section lists anything not settled yet.

## Changing a decision

Add a new dated section that names the one it replaces. Never edit or delete an
old section. An open point is closed the same way.

## Never write

- Secrets, such as passwords, tokens or keys.
- Addresses of machines.
- Account data, such as e-mail addresses, billing details or account ids. The
  GitHub login in a sign-off is the one exception.
- Measured numbers without the command that produced them.

## Example

**Example only. It records no real decision.**

```markdown
## Block checksum
### Decision
Use checksum A.
### Reason
Both CPU families compute it in hardware.
### Rejected
Checksum B: one family has no hardware support for it.
### Source
The processor makers' instruction manuals.
### Decided by
The owner, GitHub login example-user.
### Date
1 January 2030
```

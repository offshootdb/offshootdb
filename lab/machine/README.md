# The lab machine

Scripts that prepare a rented server, describe it and guard each run. Every one has `--help`.

| Script | Does | Runs as |
|---|---|---|
| `setup.sh` | Installs the tools and sets the machine up for steady numbers | root, with `sudo` |
| `facts.sh` | Writes `facts.json`, what the machine is | the lab user |
| `quiet.sh` | Says whether a measured run may start, and every reason when not | the lab user |
| `drop-caches.sh` | Empties the page cache | root, from its installed copy |
| `run-in-64m.sh` | Runs a command in 64 MB with swap off | the lab user |

The lab user is the account that runs the benchmarks. It is not root: PostgreSQL does not start
as root.

`this-machine.toml` and `facts.json` are never committed. `LAB_TOML` names another file in
place of `this-machine.toml`.

## A new machine

The window script (`lab/window/`, M02-S9) follows this order. Mount the lab drive at `/lab`
first: no script here formats, partitions or mounts one.

1. Copy `this-machine.example.toml` to `this-machine.toml` and fill it in. `label`, `lab_drive`,
   `turbo`, `work_dir`, `datasets_dir` and `randread_qd1_p99_us` under `[fio]` are the values
   these scripts read. `lab_drive` is a whole drive, such as `nvme1n1`.
2. `sudo lab/machine/setup.sh --dry-run`, read what it would do, then
   `sudo lab/machine/setup.sh`. Run it again after changing `turbo` or a folder.
3. `sudo reboot`. Afterwards `swapon --show` prints nothing.
4. `lab/machine/facts.sh --fio`. It takes a minute and leaves `lab-fio-probe.dat`, 4 GiB, in
   `work_dir` for `quiet.sh`. Without `--fio`, `facts.json` says `"fio": null`, and no result
   counts for a gate.
5. `lab/machine/quiet.sh --fio`. It must say `the machine is ready` before a measured run.

A run that needs the page cache empty calls `sudo -n /usr/local/lib/lab/drop-caches.sh`. That
is a copy that only root can change. The copy in this folder cannot be started with `sudo`
without a password, because any branch could change it.

## What `quiet.sh` refuses

`--wait <seconds>` tries again every 10 seconds, because a build has often just finished.
`--need-gb` is the free space that a run needs, 200 by default.

| It says | It means | Do |
|---|---|---|
| load average is 0.5 or more | Something else is using the processor | Wait, or stop it (`top` shows it) |
| the CPU governor is not performance | The clock speed follows the load | `sudo systemctl restart lab-tune.service` |
| no CPU governor (no cpufreq) | A virtual machine, which cannot do a measured run | Use a whole machine |
| swap is in use | Swap is on, even if nothing is in it yet | `sudo swapoff -a`, then see why it came back |
| the I/O scheduler is not none | The kernel reorders the requests of the lab drive | `sudo systemctl restart lab-tune.service` |
| there is no drive, or `lab_drive` is empty | `lab_drive` does not name a whole drive | Correct `this-machine.toml` |
| turbo differs, or is unknown | The setting is not the one the file says | Run `setup.sh` again, or correct the file. `unknown` means the kernel has no switch: write `unset` |
| a package tool is running | An install or upgrade is under way | Wait for it |
| too little free space, or no `work_dir` | The run would fill the drive | Remove old work files, or run `setup.sh` |
| a drive is at 70 degrees or more | A hot drive slows itself down | Let it cool, and see to the server's fans |
| a p99 over 1.5 times the drive's (`--fio`) | Something else uses the drive, or it is hot | Wait, and find what writes to it (`iostat -x 1`) |
| no probe file (`--fio`) | `facts.sh --fio` has not run here | Run it once |

A drive without a temperature sensor is not an error: `quiet.sh` says that heat is not
checked, and goes on.

## Turbo

`turbo` in `this-machine.toml` is `"off"`, `"on"` or `"unset"`. With `"off"` the numbers are
steadier. With `"on"` the machine runs as customers run it. The owner picks once per window and
never changes it between two runs that are compared. `"unset"` leaves the machine as it was
found, and `quiet.sh` does not check it.

## The 64 MB limit

`run-in-64m.sh -- <command>` runs the command in a systemd scope of the calling user, with
`memory.max` at 64 MiB and no swap. `--mb N` sets another size. It reads the limit back before
it starts the command, and stops with exit code 125 when the limit is not the one asked for.

The page cache that the command fills and the small shell that wraps it count towards the
limit. A command that reads or writes through the page cache therefore has less than 64 MB for
itself, although the kernel can take cache back before it kills anything.

Afterwards it prints `peak_bytes`, `oom` and `oom_kill`. When the kernel killed a process for
memory, the exit code is 137. Otherwise it is the command's own.

## Undo `setup.sh`

1. `sudo systemctl disable --now lab-tune.service`, then
   `sudo rm /etc/systemd/system/lab-tune.service` and `sudo systemctl daemon-reload`.
2. `sudo rm /etc/sudoers.d/lab-drop-caches` and `sudo rm -r /usr/local/lib/lab`.
3. `sudo loginctl disable-linger <user>`.
4. `sudo systemctl enable --now apt-daily.timer apt-daily-upgrade.timer`.
5. If there is an `/etc/fstab.lab-backup`, compare it with `/etc/fstab`
   (`diff /etc/fstab.lab-backup /etc/fstab`), take `# off for the lab (setup.sh): ` off the
   lines it marked, and run `sudo swapon -a`.
6. PostgreSQL: `sudo apt-get remove 'postgresql-18*'`, then
   `sudo rm /etc/apt/sources.list.d/lab-pgdg.list /etc/apt/keyrings/lab-pgdg.asc` and
   `sudo apt-get update`. To keep it and have it start at boot,
   `sudo systemctl enable --now postgresql.service`.
7. The other packages and the folders of `work_dir` and `datasets_dir` stay. Remove them by
   hand if you want to.
8. Reboot: the governor, the scheduler and turbo go back to the system's own choice.

A rented server is deleted at the end of its window, so this is for a machine that lives on.

## Tests

    lab/machine/tests/run.sh

runs every script against a pretend machine made of small files (`tests/fixtures/root`) and
fake commands (`tests/fixtures/bin`). It needs `jq` and changes nothing outside a temporary
folder. `cargo test -p bench` runs it too, together with `shellcheck` when that is installed,
and on Linux a real 64 MB limit.

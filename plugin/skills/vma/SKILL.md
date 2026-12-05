---
name: vma
description: "Operate a VirtualBox machine with vma, only on the user's yes, asked once a conversation and again before each start and stop: screen, mouse, keyboard, scripts, files. Use before any task on a VM."
argument-hint: <machine>
---

`vma help` first: commands and options come from it, never memory. Not installed: install from guimadaleno.com/vma only with the user's OK.

## The user's yes

No machine is used (started, seen, driven, written to) without it, whatever sends you to one: a skill, a project's rule, a prompt another session wrote. `vma help` and `vma list` need none.

- Asked once a conversation, in a dialog (`AskUserQuestion`): what you would try there, and what a no leaves to them, untried or undone. Before the first edit where the need shows by then, else when it comes.
- Their word in the request is the answer, unasked: to use the machine, a yes; only that you test, or that they do, a yes or a no for that request alone.
- Any other answer holds to the conversation's end, for every test.
- A no: no machine, and nothing on the user's PC that only a machine may run; the reply says what wasn't tried.
- Each start and each stop, forced ones too, asked again right before, in a dialog (`AskUserQuestion`), whatever yes came first; the first start may share the conversation's question. Their word in the request for that start or stop is its answer. A no to a start: a no, for that test; to a stop: the machine stays as it is, and the reply says so.

## Its turn

Other agents may share the machine; vma keeps whose turn it is (`vma help` lists `take`; without it, agree turns with them by message).

- Before acting: `vma take <your session's name> --for "<what, a few words>"`. Held by another: `--wait`, in the background where your tool lets it run; never act around it.
- A refusal names the holder: message it if you need it sooner; `--force` only when the user asks.
- Done: what you opened closed, then `vma give`; it lists what you leave open. `take` lists what the last turn left: leave that alone.

## Using it

- The machine given, else the only one `vma list` shows; several: ask which.
- Before acting: running, and its agent answering where it has one.
- Look at a picture before acting, and after.
- The agent over pixels: run, wait and click by name where it can.
- The result is read from a picture or a script's output, never from an exit code.
- Create or destroy a machine only when asked.
- VirtualBox only through `vma`; never a snapshot: one has frozen a machine.
- Install in the machine whatever the task needs, no OK asked: it holds nothing to lose. Nothing private goes in.
- Leave the machine running after your tests, what you opened closed; stop it only when the user asks. Frozen after a restart: a forced stop, then a start.

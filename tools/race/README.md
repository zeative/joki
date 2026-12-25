# Joki against Freefall

[Freefall](https://github.com/walidboulanouar/freefall) is the best known open source alternative to OpenAI Skydive. We gave it the same eight tasks as Joki, on the same pages, with the same words, the same model and the same judge.

## Claude Sonnet 5.5

Three runs each, 25 December 2026. Where it did not end well, it says so.

| Task | Joki | Freefall |
| --- | --- | --- |
| Fill in a form from a letter in another window | 23&nbsp;s<br>21&nbsp;s<br>23&nbsp;s | 241&nbsp;s (out of time, 11/13 right)<br>243&nbsp;s (out of time, 13/13 right)<br>244&nbsp;s (out of time, 6/13 right) |
| Book four seats next to each other | 11&nbsp;s<br>10&nbsp;s<br>10&nbsp;s | 75&nbsp;s<br>185&nbsp;s<br>192&nbsp;s |
| Escalate the three most expensive late orders | 15&nbsp;s<br>15&nbsp;s<br>15&nbsp;s | 35&nbsp;s<br>78&nbsp;s<br>38&nbsp;s (stuck, 0/1 right) |
| Draw support and resistance on a chart | 32&nbsp;s<br>28&nbsp;s<br>60&nbsp;s | 53&nbsp;s<br>209&nbsp;s<br>226&nbsp;s (out of turns) |
| Find a walking route on a map | 13&nbsp;s<br>12&nbsp;s<br>16&nbsp;s | 44&nbsp;s<br>47&nbsp;s<br>16&nbsp;s |
| Draw a flow chart of a login | 28&nbsp;s<br>29&nbsp;s<br>47&nbsp;s | 28&nbsp;s<br>40&nbsp;s<br>28&nbsp;s |
| Adjust a photo and export it | 16&nbsp;s<br>13&nbsp;s<br>15&nbsp;s | 11&nbsp;s<br>11&nbsp;s<br>20&nbsp;s (4/5 right) |
| Move the cards that are due soon | 10&nbsp;s<br>9&nbsp;s<br>11&nbsp;s | 15&nbsp;s<br>9&nbsp;s<br>10&nbsp;s |

## Claude Haiku 5.5

One run each.

| Task | Joki | Freefall |
| --- | --- | --- |
| Fill in a form from a letter in another window | 25&nbsp;s | 242&nbsp;s (out of time, 4/13 right) |
| Book four seats next to each other | 14&nbsp;s | 108&nbsp;s |
| Escalate the three most expensive late orders | 37&nbsp;s | 218&nbsp;s (gave up, 0/1 right) |
| Draw support and resistance on a chart | 98&nbsp;s (only half of it, as it said itself) | 242&nbsp;s (out of time) |
| Find a walking route on a map | 17&nbsp;s | 38&nbsp;s |
| Draw a flow chart of a login | 27&nbsp;s | 56&nbsp;s |
| Adjust a photo and export it | 25&nbsp;s | 40&nbsp;s |
| Move the cards that are due soon | 10&nbsp;s | 24&nbsp;s |

The chart, the map and the flow chart have no score. [This is what both left behind](by-eye.jpg), so judge for yourself. Everything else is in [results.json](results.json).

## On a real Mac

One run each in GitHub Actions, with Claude Sonnet 5.6 over the API. Here Freefall used its own hands, through its own command line. That one does not send the list of elements, which only its app does.

| Task | Joki | Freefall |
| --- | --- | --- |
| Fill in a form from a letter in another window | **45&nbsp;s** | stopped after 64&nbsp;s, nothing right |
| Book four seats next to each other | 34&nbsp;s | **33&nbsp;s** |
| Escalate the three most expensive late orders | **29&nbsp;s** | stopped after 6&nbsp;s |
| Adjust a photo and export it | **41&nbsp;s** | 118&nbsp;s |
| Move the cards that are due soon | 24&nbsp;s | **14&nbsp;s** |

Both times that it stopped, it refused to type because the window it had just clicked was not in front yet. These Macs are virtual, and slow for both.

## The rules

- **The tasks** are the ones in [`tools/exam`](../exam): `tasks.sh` has the sentences, `pages` has the pages and `judge.py` compares what the page ended up with to what was asked.
- **The time** runs from the request until the app says that it is finished, and at most four minutes or, for Freefall, 60 turns.
- **The model** is the same Claude Code on the same subscription for both, at low effort. Freefall also uses a small, fast model for its quick decisions, as it does by default. That was Claude Haiku 5.5.
- **The computer** is the same Linux container for both, with five processor cores.

## What to know before you quote this

- **It is a home game.** The pages are ours, and Joki was made faster while it was tested on them. Nothing in Joki knows these pages, but Freefall has never seen them either.
- **Freefall got its hands from us.** Its Linux client refuses to use the pointer in version 0.3.1, so [`hands.py`](hands.py) moves the mouse and types for it, and [`tree.py`](tree.py) gives it the list of elements that its Mac app would send. Reading, planning, checking and deciding when it is finished is all its own code, unchanged, at commit `a85dec9`.
- **Every question was answered with yes.** Freefall asks before risky steps, and here nobody made it wait.
- **This is not its Mac app.** That one was not raced, and it may do better.
- **Three runs are few.** The same task can take either of them twice as long the next time. The chart and the flow chart show it.

## Run it again

You need Docker and a Claude Code that is signed in.

```bash
git clone https://github.com/walidboulanouar/freefall /tmp/freefall && git -C /tmp/freefall checkout a85dec9
docker build -t joki-exam - < tools/exam/Dockerfile
docker build -t joki-race -f tools/race/Dockerfile /tmp/freefall
FREEFALL=/tmp/freefall MODEL=sonnet tools/race/run.sh out/freefall form seats fleet chart route flow studio board
JOKI=<joki built with --features e2e> MODEL=sonnet tools/exam/run.sh out/joki form seats fleet chart route flow studio board
```

Something unfair in here? [Tell us](https://github.com/zeative/joki/issues), and we will run it again.

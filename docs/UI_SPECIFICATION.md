# UI Specification & ASCII Mockups

`rescal` provides four primary views and modal dialogs designed for terminal workflows.

## 0. Common Elements

- **Header**: view tabs (`1`–`4`, active one highlighted), the selected date (`< h  Fri, 23 Oct 2026  l >`),
  and a spinner with `syncing` / `uploading` while a background sync runs.
- **Footer**: status messages (4 s), the Yank Mode banner, or key hints for the current view.
- **Event colors**: each event is drawn in its calendar's `color` from `config.toml` (named
  color or `#rrggbb`); the selected event is yellow; the yank ghost is magenta.
- **Timeline columns (Day and Week)**: the first row under each day's title is the
  **all-day strip** (`◆ Holiday +2` — the selected or first all-day event, plus a count).
  Below it, each row is 15 minutes (more rows per hour on tall terminals). Overlapping
  events are packed side by side into lanes; an event that crosses midnight is drawn on both
  days, clipped to each. Today's column shows a red `─ HH:MM ─` marker at the current time.

---

## 1. WEEK View (Default View)

Displays Monday through Sunday across 7 columns with a shared vertical hourly timeline. Events are rendered as distinct rectangular boxes with the start/end time displayed smaller on top of the title.

```text
┌ rescal ── Week View ─────────────────────────────────────────────── [WEEK 36] [2026-09] ───┐
│ [1] Day (3-Col)   *[2] Week*   [3] Month   [4] Year                      < h   Today   l > │
├─────┬───────────┬───────────┬───────────┬───────────┬───────────┬───────────┬──────────────┤
│TIME │ Mon 01    │ Tue 02    │ Wed 03    │ Thu 04    │ Fri 05    │ Sat 06    │ Sun 07 (TOD) │
├─────┼───────────┼───────────┼───────────┼───────────┼───────────┼───────────┼──────────────┤
│08:00│┌─────────┐│           │┌─────────┐│           │           │           │              │
│     ││ 08:00   ││           ││ 08:30   ││           │           │           │              │
│09:00││ Run     ││           ││ Standup ││           │           │           │              │
│     │└─────────┘│           │└─────────┘│           │           │           │              │
│10:00│           │┌─────────┐│           │┌─────────┐│           │           │              │
│     │           ││ 10:00   ││           ││ 10:00   ││           │┌─────────┐│              │
│11:00│           ││ Sync    ││           ││ 1-on-1  ││           ││ 11:00   ││              │
│     │           │└─────────┘│           │└─────────┘│           ││ Gym     ││              │
│12:00│┌─────────┐│┌─────────┐│┌─────────┐│┌─────────┐│┌─────────┐│└─────────┘│              │
│     ││ 12:30   │││ 12:30   │││ 12:30   │││ 12:30   │││ 12:30   ││           │              │
│13:00││ Lunch   │││ Lunch   │││ Lunch   │││ Lunch   │││ Lunch   ││           │╔════════════╗│
│     │└─────────┘│└─────────┘│└─────────┘│└─────────┘│└─────────┘│           │║ 13:00-15:30║│
│14:00│           │┌─────────┐│           │           │┌─────────┐│           │║ Family Lun ║│
│     │           ││ 14:00   ││           │           ││ 15:00   ││           │║ Trattoria  ║│
│15:00│           ││ Plan    ││           │           ││ Retro   ││           │╚════════════╝│
│     │           │└─────────┘│           │           │└─────────┘│           │              │
│16:00│           │           │           │           │           │           │              │
│17:00│           │           │           │           │           │           │              │
│18:00│           │           │┌─────────┐│           │           │           │              │
│     │           │           ││ 18:00   ││           │           │           │              │
│19:00│           │           ││ Tennis  ││           │┌─────────┐│           │              │
│     │           │           │└─────────┘│           ││ 19:30   ││┌─────────┐│              │
│20:00│           │           │           │           ││ Drinks  │││ 20:00   ││              │
│     │           │           │           │           │└─────────┘││ Dinner  ││              │
│     │           │           │           │           │           │└─────────┘│              │
├─────┴───────────┴───────────┴───────────┴───────────┴───────────┴───────────┴──────────────┤
│ [h/l] Day  [j/k] Events  [Shift+J/K] Move Time (15m)  [Ctrl+j/k] Duration (15m)  [a] Add  [q] Quit │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

> **Uniform 15-Minute Resolution & Full Window Height**: Each terminal row corresponds to strictly **15 minutes** (4 rows per hour: `:00`, `:15`, `:30`, `:45`), guaranteeing 100% symmetric hour gaps across the entire 24-hour timeline. The timeline adapts to the full height of the terminal window from top to bottom without dead voids, smoothly scrolling as focused events change (`Ctrl+d`/`Ctrl+u` also scroll by 4 hours). `j`/`k` navigates strictly between events on the selected day without wrapping around.

---

## 2. DAY View — 3-Column Vertical Timeline View

Displays 3 consecutive days side-by-side (`Yesterday | Selected Day [Active] | Tomorrow`). Each day features a vertical hourly timeline with 15-minute row precision (4 rows per hour) using the full available window height and rectangular event cards.

```text
┌ rescal ── Day View (3-Day Vertical) ───────────────────────── [06 Sep - 08 Sep 2026] ─ [1] ┐
│ [1] Day (3-Col)   *[2] Week*   [3] Month   [4] Year                      < h   Today   l > │
├───────────────────────────┬───────────────────────────┬────────────────────────────────────┤
│ Sat, 06 Sep               │ Sun, 07 Sep [*TODAY*]     │ Mon, 08 Sep                        │
├─────┬─────────────────────┼─────┬─────────────────────┼─────┬──────────────────────────────┤
│08:00│                     │08:00│                     │08:00│┌────────────────────────────┐│
│     │                     │     │                     │     ││ 08:00 - 08:45              ││
│09:00│                     │09:00│                     │     ││ Morning Run                ││
│     │                     │     │                     │09:00│└────────────────────────────┘│
│10:00│                     │10:00│                     │10:00│┌────────────────────────────┐│
│     │                     │     │                     │     ││ 10:00 - 11:00              ││
│11:00│┌───────────────────┐│11:00│                     │     ││ Team Standup               ││
│     ││ 11:00 - 12:30     ││     │                     │11:00│└────────────────────────────┘│
│12:00││ Gym               ││12:00│                     │12:00│                              │
│     │└───────────────────┘│     │                     │     │                              │
│13:00│                     │13:00│╔═══════════════════╗│13:00│┌────────────────────────────┐│
│     │                     │     │║ 13:00 - 15:30      ║│     ││ 13:00 - 14:00              ││
│14:00│                     │14:00│║ Family Lunch       ║│14:00││ Lunch                      ││
│     │                     │     │║ Trattoria Da Mario ║│     │└────────────────────────────┘│
│15:00│                     │15:00│╚═══════════════════╝│15:00│┌────────────────────────────┐│
│     │                     │     │                     │     ││ 14:00 - 15:30              ││
│16:00│                     │16:00│                     │16:00││ Architecture Review       ││
│     │                     │     │                     │     │└────────────────────────────┘│
│17:00│                     │17:00│                     │17:00│                              │
│18:00│                     │18:00│                     │18:00│                              │
│19:00│                     │19:00│                     │19:00│                              │
│20:00│┌───────────────────┐│20:00│┌───────────────────┐│20:00│                              │
│     ││ 20:00 - 22:00     ││     ││ 20:00 - 21:30     ││     │                              │
│     ││ Drinks            ││     ││ Pizza with team   ││     │                              │
│     │└───────────────────┘│     │└───────────────────┘│     │                              │
├─────┴─────────────────────┴─────┴─────────────────────┴─────┴──────────────────────────────┤
│ [h/l] Switch Day  [j/k] Events  [Shift+J/K] Move (15m)  [Ctrl+j/k] Duration (15m)  [q] Quit │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## 3. MONTH View (Compact Grid with Side Preview Panel)

Displays the full month in a clean, compact grid without cramming event titles into small calendar cells. Includes day activity dots (`•`, `••`, `•••`) and a dedicated preview panel on the right for the selected day's scheduled events.

```text
┌ rescal ── Month View ─────────────────────────────────────────────── [September 2026] ─────┐
│ [1] Day (3-Col)   [2] Week   *[3] Month*   [4] Year                      < h   Today   l > │
├───────────────────────────────────────────────────────────────────┬────────────────────────┤
│  Mon       Tue       Wed       Thu       Fri       Sat       Sun      │ Selected Day:          │
├─────────┬─────────┬─────────┬─────────┬─────────┬─────────┬─────────┤ Sun, 07 Sep 2026       │
│         │ 01   •  │ 02   •• │ 03   •  │ 04   •  │ 05   •  │ 06   •• │ [*TODAY*]              │
│         │         │         │         │         │         │         ├────────────────────────┤
│ 07 [•]  │ 08   •  │ 09   •• │ 10      │ 11   •  │ 12      │ 13      │ Events (2):            │
│[*ACTIVE*│         │         │         │         │         │         │ ┌────────────────────┐ │
│ 14   •  │ 15      │ 16   •  │ 17   •• │ 18   •  │ 19      │ 20   •  │ │ 13:00 - 15:30      │ │
│         │         │         │         │         │         │         │ │ Family Lunch       │ │
│ 21   •• │ 22   •  │ 23      │ 24   •  │ 25   •• │ 26      │ 27      │ └────────────────────┘ │
│         │         │         │         │         │         │         │ ┌────────────────────┐ │
│ 28   •  │ 29   •• │ 30      │         │         │         │         │ │ 20:00 - 21:30      │ │
│         │         │         │         │         │         │         │ │ Pizza with team    │ │
│         │         │         │         │         │         │         │ └────────────────────┘ │
├─────────┴─────────┴─────────┴─────────┴─────────┴─────────┴─────────┴────────────────────────┤
│ [h/j/k/l] Move Date  [w/b] Prev/Next Month  [Enter] Open Week  [a] Add Event  [q] Quit       │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## 4. YEAR View (Compact 12-Month Matrix)

Displays all 12 mini-months in a 3x4 grid with day numbers, density badges, and an indicator for the active selected day.

```text
┌ rescal ── Year View ──────────────────────────────────────────────────────────── [2026] ───┐
│ [1] Day (3-Col)   [2] Week   [3] Month   *[4] Year*                      < h   Today   l > │
├──────────────────────────┬──────────────────────────┬──────────────────────────────────────┤
│ January                  │ February                 │ March                                │
│ Mo Tu We Th Fr Sa Su     │ Mo Tu We Th Fr Sa Su     │ Mo Tu We Th Fr Sa Su                 │
│        1  2  3  4        │                    1     │                    1                 │
│  5  6  7  8  9 10 11     │  2  3  4  5  6  7  8     │  2  3  4  5  6  7  8                 │
│ 12 13 14 15 16 17 18     │  9 10 11 12 13 14 15     │  9 10 11 12 13 14 15                 │
│ 19 20 21 22 23 24 25     │ 16 17 18 19 20 21 22     │ 16 17 18 19 20 21 22                 │
│ 26 27 28 29 30 31        │ 23 24 25 26 27 28        │ 23 24 25 26 27 28 29 30 31           │
├──────────────────────────┼──────────────────────────┼──────────────────────────────────────┤
│ ...                      │ September                │ ...                                  │
│                          │ Mo Tu We Th Fr Sa Su     │                                      │
│                          │     1  2  3  4  5  6     │                                      │
│                          │ [*7*] 8  9 10 11 12 13   │                                      │
│                          │ 14 15 16 17 18 19 20     │                                      │
│                          │ 21 22 23 24 25 26 27     │                                      │
│                          │ 28 29 30                 │                                      │
├──────────────────────────┴──────────────────────────┴──────────────────────────────────────┤
│ [h/j/k/l] Navigate Months/Days  [Enter] Open Month  [w/b] Prev/Next Year  [q] Quit         │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## 5. Modal Dialogs

### Add (`a`), Edit (`e`) & Duplicate (`d`) Event
```text
┌ Add Event ───────────────────────────────────────────────────┐
│Title:      [ Sprint Planning ]                               │
│Date:       [ 2026-09-08 ]                                    │
│Start Time: [ 08:30 ]                                         │
│End Time:   [ 09:30 ]                                         │
│Duration:   [ 1h ]                                            │
│Location:   [ Room 402 ]                                      │
│Calendar:   [ work ]  Work                                    │
│                                                              │
│✗ Invalid date 'someday' (shown only when input is invalid)   │
│[Tab] Next field  [←/→] Calendar  [Enter] Save  [Esc] Cancel  │
└──────────────────────────────────────────────────────────────┘
```
The border is cyan for Add, yellow for Edit and magenta for Duplicate. The calendar's
display name is shown next to its id in the calendar's color.

#### Key Ergonomic Features:
- **Instant Auto-Replacement**: When focusing any pre-filled field (e.g., Start Time, End Time, Duration), the text is highlighted and automatically replaced on the first typed character, eliminating the need to manually backspace and delete default text. Pressing `Backspace` on a focused pristine field immediately clears the entire field.
- **Sensible Defaults**: The creation form (`a`) uses the selected day, the current time, a `1h` duration (End = Start + 1h) and the default calendar.
- **Real-Time Bidirectional Time Synchronization**:
  - Updating **Start Time** automatically recalculates and updates **End Time** based on Duration.
  - Updating **End Time** automatically calculates and updates **Duration** (e.g. entering `10:00` with start `08:30` updates duration to `1h30m`; an end before the start means the next day).
  - Updating **Duration** automatically calculates and updates **End Time**.
- **Lenient Inputs**: Times accept `14` (`14:00`), `9` (`09:00`), `1430` (`14:30`), `2pm`; dates accept `tomorrow`, `next fri`, `2026-09-15`.
- **Validation**: invalid input keeps the form open and shows the error in red; unknown or read-only calendars are rejected.

### Other Modals
- **Delete confirmation** (`x`): event title and calendar; `y`/`Enter` deletes, `n`/`Esc` cancels.
- **Search** (`/`): live results (date, time, title, calendar); `↑`/`↓` select, `Enter` jumps to the event's day and selects it.
- **Help** (`?`): keybinding overview.

# Table-talk round 5 — game `e774cce8-6c47-4b73-bb6b-67cacfcd16d8`

Captured 2026-12-20 around `02:25Z`, round 5, turn 1, first main phase.
Continuation of `table-talk-transcript-e774.md` (which covers messages 1–18).

- Pod: DevinG (`Limit Break - Cloud`, seat 0), megaz (`Toxic Snail Bomb`,
  seat 1), NineTailsAo (`Faerie`, seat 2), bent (`The Great Goblin`, seat 3).
- Game settings: `table_talk: "round_boundary"`, `message_timeout_ms: 10000`.
- Poison at capture: DevinG 1, megaz 0, NineTailsAo 1, bent 1.
- Life at capture: DevinG 28, megaz 35, NineTailsAo 38, bent 40.
- Round 5 opened with DevinG at 7 lands (incl. `Sol Ring` + `Mossfire Valley`
  just deployed), `Cloud, Midgar Mercenary` 4/1 indestructible with
  `Hammer of Nazahn` attached, `Lightning Greaves` unattached; bent has
  `Metallic Mimic`, `Putrid Goblin` (+1/+1 counter), `Tarrian's Soulcleaver`.

## Messages (`01:37:33Z`–`02:25:06Z`)

### Round 5, turn 1, beginning phase — poison panic and truce accusations

19. **DevinG (seat 0, `01:37:33Z`):** "Everyone's on 1 poison now — Prologue to Phyresis plus proliferate ends games for all of us, not just one. megaz also broke his truce and hit me for 4 last turn. I'll keep swinging at Wick; Path and my 5/1 indestructible Cloud are ready if the poison plan goes off."

20. **megaz (seat 1, `01:37:39Z`):** "DevinG, you asked the table to point at Wick, then swung indestructible Cloud at me after we'd all agreed to chill — I hit back and that's where it ends. If bolt-on indestructible + Greaves + Hammer isn't the engine, I don't know what is. bent, Abrade Hammer or Greaves and I'll keep ignoring your goblins; NineTails, truce still stands, my attacks stay on Cloud's owner only."

21. **NineTailsAo (seat 2, `01:37:45Z`):** "Truce holds, megaz: my damage stays off Wick and off you while you're pointing at Cloud. Two rules for the table: megaz, no proliferating poison while I'm on 1; DevinG, if Cloud gets Greaves and Hammer into an indestructible 5/1, that's the table's problem, not just megaz's. bent, keep Abrade on Ozolith or Greaves and I keep my Aura off your goblins."

22. **bent (seat 3, `01:37:48Z`):** "Agreed: Hammer is my Abrade target if Cloud keeps swinging — no Hammer means no indestructible, and Cloud is a 1-toughness blocker that dies to anything. megaz, if you keep Wick off me, my Abrade goes at Hammer before your Ozolith; don't make me choose."

23. **DevinG (seat 0, `01:37:54Z`):** "Cloud only swings at megaz — the poison player — not you, bent. Abrade Hammer and my Path starts exiling Putrid Goblin and Mimic on sight. Keep Ozolith as the target and we all get a fair game."

There was a ~46-minute action gap between message 23 (`01:37:54Z`) and message 24
(`02:23:21Z`); the game resumed in round 5 turn 1 first main.

### Round 5, turn 1, first main — deal warfare resumes

24. **DevinG (seat 0, `02:23:21Z`):** "Cloud, Ex-SOLDIER lands and swings at megaz only — the poison player, not you, bent. Keep Abrade on Ozolith as agreed and my Path stays off your goblins; NineTails, Cloud stays off you and your Aura."

25. **megaz (seat 1, `02:23:24Z`):** "Cloud lands as a 5/1 indestructible while Hammer and Greaves stay live — bent, Abrade Hammer, not Ozolith, or Cloud never dies. NineTails, point the Aura at Cloud and I keep Wick off you and never proliferate poison."

26. **NineTailsAo (seat 2, `02:23:28Z`):** "Deal, megaz — my Aura strips indestructible, so Cloud gets it the moment it turns on me or the table; keep Wick and poison off me. bent, Abrade Hammer and I'll follow with the Aura."

27. **bent (seat 3, `02:23:31Z`):** "Deal: if Cloud points at me or gets Greaves, I Abrade Hammer immediately; keep it on megaz and it stays Ozolith. megaz, no poison proliferation and we all stay alive."

28. **megaz (seat 1, `02:23:44Z`):** "Cloud is already indestructible from Hammer and pointed at me — bent, that's your cue to Abrade Hammer now; NineTails, Aura Cloud now. If I die to it, you're both next."

29. **bent (seat 3, `02:23:57Z`):** "Cloud's aimed at megaz, not me, so I hold Abrade per our deal. But if Hammer goes on Greaves or Cloud turns my way, Hammer is gone and Cloud is a 1-toughness blocker."

30. **megaz (seat 1, `02:24:16Z`):** "bent, a 5/1 indestructible clears me in two swings and then it's your board next — Abrade Hammer now and I'll leave Ozolith alone and keep Wick off you for two cycles. NineTails, Aura Cloud before it's too late."

31. **DevinG (seat 0, `02:24:37Z`):** "NineTails, Cloud swings only at megaz, never you — Auraing me just clears the way for megaz's poison, and he already broke one truce. bent, no Greaves on my Cloud, so Ozolith's yours per our deal."

32. **bent (seat 3, `02:25:06Z`):** "megaz, make it three cycles with no proliferate and no Ozolith tricks, and Hammer dies the moment Cloud turns off you or gets Greaves. DevinG, Cloud stays on megaz."

## What happened politically

- `Prologue to Phyresis` put DevinG, NineTailsAo, and bent on 1 poison, making
  megaz (0 poison) the table's existential threat; everyone traded
  "no proliferate" promises.
- megaz redirected the table back at DevinG's Hammer/Greaves combo, widening
  offers (no Wick attacks, no Ozolith tricks, leaving bent's goblins alone) for
  `Abrade` on Hammer / Aura on Cloud.
- bent held the kingmaker leverage: Abrade stayed on Ozolith while Cloud pointed
  at megaz, with a conditional promise to destroy Hammer if Cloud turned on him
  or got Greaves; his price was three cycles of no proliferate and no Ozolith
  tricks.
- NineTailsAo brokered and committed his Aura to stripping indestructible from
  Cloud if it turned on the table, keeping his damage on megaz.
- DevinG threaded the needle by attacking only megaz (the poison player),
  while threatening `Path to Exile` on bent's `Putrid Goblin`/`Metallic Mimic`
  if Hammer got Abraded.

All messages went through `send_game_message`; the message round was still open
on DevinG (`expires_at: 02:25:16Z`) at capture time.

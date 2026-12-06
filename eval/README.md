# Model evaluation

This is a manual, model-level check. It indexes a fixture vault, retrieves context for each
question, asks the configured Ollama model, and verifies that expected source paths appear as
`[source: path]` citations.

It is not part of `cargo test` because it needs Ollama and a model.

## Run

From the repository root:

```powershell
.\eval\run.ps1
```

or on macOS/Linux:

```bash
./eval/run.sh
```

The fixture field `vault` is resolved relative to the fixture file. `model` can be overridden:

```powershell
$env:RAGAMUFFIN_EVAL_MODEL = "gemma4:26b"
.\eval\run.ps1
```

Exit code is non-zero if any expected source is missing from the answer.

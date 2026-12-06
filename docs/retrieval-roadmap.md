# Retrieval roadmap

The current default is a fast top-k lookup: 30 lexical and 30 vector candidates, fused with RRF,
then the top 6 chunks go to the model. That is useful for narrow questions and insufficient for
whole-vault or whole-codebase questions.

## Survey mode (first pass, implemented)

`/survey <question>` summarizes every indexed file in bounded batches, reduces those summaries
until the digest fits the model context, then answers from the digest.

- Does not change Strict/Creative; it applies only to the current message.
- Keeps Stop/cancel working between batches.
- Per-file input is bounded (12k characters), so very large files are sampled rather than read
  line-by-line.
- Summaries are cached by model + file content under `.muffindata/cache/surveys/`; unchanged files are
  reused on the next survey.

## Next tasks

1. **Depth selector** — implemented: Quick / Deep / Survey, per message.
   - `/survey` remains the keyboard alias.
   - Generation style (Strict/Creative) remains independent.

2. **Coverage panel** — implemented.
   - Quick answers show retrieved chunk/file counts.
   - Survey answers show summarized, cached and omitted file counts.
   - Answers cite `[source: path]`; coverage reports verified/total citations.

3. **Deep search / agentic loop**
   - Multi-query retrieval, per-file diversity, and a bounded planner are implemented.
   - Available tool actions: file list in the planner prompt, `search`, `read`, `outline`, `grep`.
   - Next: model-level evaluation.

4. **Fast-query improvements**
   - Raise candidate depth and top-k modestly.
   - Cap chunks per file so one file cannot dominate.
   - Add multi-query expansion and optional reranking.

5. **Evaluation** — started.
   - Hermetic source-recall fixture in `app/tests/retrieval_recall.rs`.
   - Model-level fixture at `eval/story.json`; checks that answers cite the expected source paths.
   - Next: larger fixture vaults and answer-quality assertions beyond citations.

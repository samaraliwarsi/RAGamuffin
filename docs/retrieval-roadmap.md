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
- No summary cache yet: a survey reruns every file summary.

## Next tasks

1. **Survey cache**
   - Store per-file summaries under the vault's generated data directory.
   - Key by file path plus content hash; invalidate on sync.
   - Reuse unchanged summaries; show cache hits in progress.

2. **Depth selector**
   - Composer control: Quick / Deep / Survey, per message.
   - `/survey` remains the keyboard alias.
   - Keep generation style (Strict/Creative) independent.

3. **Coverage panel**
   - Show files searched, files summarized/read, and files omitted.
   - Attach citations to survey answers.

4. **Deep search / agentic loop**
   - Tools: list files, outline, search, read section, grep.
   - Planner decides when to search again; bounded step count.
   - Better for code navigation than summarizing every file.

5. **Fast-query improvements**
   - Raise candidate depth and top-k modestly.
   - Cap chunks per file so one file cannot dominate.
   - Add multi-query expansion and optional reranking.

6. **Evaluation**
   - Fixture vaults with known answers and expected source files.
   - Track recall of expected sources, not just answer plausibility.

// When a language dropdown is changed, the old result on screen was produced
// with the *previous* options, so it is stale: the user had to press Enter to
// get a result for the new selection. Re-run the translation right away
// instead — but only when that can't make things worse than leaving the stale
// (still readable) result in place.

export function canRetranslateNow({ inputText, deepseekApiKey, deepseekModel } = {}) {
  const text = typeof inputText === "string" ? inputText.trim() : "";
  // Nothing typed: there is nothing to translate, and re-running would wipe the
  // current output for no reason.
  if (!text) return false;
  // Missing DeepSeek key would only replace the current result with an inline
  // error. The existing "请先在设置中配置 DeepSeek API Key" hint still shows up
  // when the user asks for it.
  const key = typeof deepseekApiKey === "string" ? deepseekApiKey.trim() : "";
  if (!key) return false;
  // Same for a missing or non-DeepSeek model: the request would fail after the
  // old readable result had already been cleared.
  const model = typeof deepseekModel === "string" ? deepseekModel.trim() : "";
  if (!model || !model.startsWith("deepseek")) return false;
  return true;
}

import test from "node:test";
import assert from "node:assert/strict";

import { canRetranslateNow } from "./retranslate.mjs";

test("有已输入文本时，换语言可以立刻重翻", () => {
  assert.equal(
    canRetranslateNow({ inputText: "你好", deepseekApiKey: "sk-x", deepseekModel: "deepseek-flash" }),
    true,
  );
});

test("输入框为空时不重翻，避免白刷一次输出", () => {
  assert.equal(canRetranslateNow({ inputText: "", deepseekApiKey: "sk-x" }), false);
  assert.equal(canRetranslateNow({ inputText: "   \n ", deepseekApiKey: "sk-x" }), false);
  assert.equal(canRetranslateNow({ inputText: undefined, deepseekApiKey: "sk-x" }), false);
});

test("没配 DeepSeek Key 时不重翻，别把已有结果换成报错", () => {
  assert.equal(
    canRetranslateNow({ inputText: "你好", deepseekApiKey: "" }),
    false,
  );
  assert.equal(
    canRetranslateNow({ inputText: "你好", deepseekApiKey: "sk-x", deepseekModel: "deepseek-flash" }),
    true,
  );
});

test("模型为空或不是 DeepSeek 时不重翻，避免清掉旧结果", () => {
  assert.equal(
    canRetranslateNow({
      inputText: "你好",
      deepseekApiKey: "sk-x",
      deepseekModel: "",
    }),
    false,
  );
  assert.equal(
    canRetranslateNow({
      inputText: "你好",
      deepseekApiKey: "sk-x",
      deepseekModel: "gpt-4o-mini",
    }),
    false,
  );
  assert.equal(
    canRetranslateNow({
      inputText: "你好",
      deepseekApiKey: "sk-x",
      deepseekModel: "deepseek-chat",
    }),
    true,
  );
});

test("参数缺失时按不重翻处理", () => {
  assert.equal(canRetranslateNow(), false);
  assert.equal(canRetranslateNow({}), false);
});

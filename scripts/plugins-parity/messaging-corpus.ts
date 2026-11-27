// eslint-disable-next-line @typescript-eslint/no-require-imports
const { inspectPayload, readTopic } = require(`${process.env.TS_DIR}/src/plugins/messaging`);
const nest = (n: number): unknown => (n === 0 ? 1 : [nest(n - 1)]);
const nestObj = (n: number): unknown => (n === 0 ? "x" : { k: nestObj(n - 1) });
const topics: unknown[] = [undefined, null, 5, "", "   ", "playing", " playing ", "Roster:v1", "a".repeat(64), "a".repeat(65), "-lead", ".lead", "has space", "slash/no", "ok_under.score-dash:colon", "é", "Kelvin", "ß", "a\n"];
const payloads: string[] = [
  "null", "1", "1.5", "true", '"text"', '""', "[]", "{}", '{"v":1,"game":"Factorio"}',
  JSON.stringify(nest(7)), JSON.stringify(nest(8)), JSON.stringify(nest(9)), JSON.stringify(nestObj(8)), JSON.stringify(nestObj(9)),
  JSON.stringify(Array.from({ length: 511 }, (_, i) => i)), JSON.stringify(Array.from({ length: 512 }, (_, i) => i)),
  JSON.stringify(Object.fromEntries(Array.from({ length: 600 }, (_, i) => ["k" + i, i]))),
  '{"__proto__":{"x":1}}', '{"a":{"constructor":1}}', '{"prototype":[]}', '{"a":[[[[[[[[1]]]]]]]],"__proto__":1}',
  JSON.stringify("x".repeat(8190)), JSON.stringify("x".repeat(8191)), JSON.stringify("😀".repeat(2047)), JSON.stringify("😀".repeat(2048)),
  JSON.stringify(["é".repeat(4000)]), '{"a":"\\u00e9\\n\\t\\"q\\"","b":null}',
];
const out = {
  topics: topics.map((input) => ({ ...(input === undefined ? {} : { input }), output: readTopic(input) })),
  payloads: [{ output: inspectPayload(undefined) }, ...payloads.map((p) => { const input = JSON.parse(p); return { input, output: inspectPayload(input) }; })],
};
console.log(JSON.stringify(out));

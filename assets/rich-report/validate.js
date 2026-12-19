"use strict";

// Bounded interpreter for the declarative keywords used by the two bundled schemas.
function validateReportJson(raw, schema) {
  if (raw.length > 1024 * 1024) throw new Error("블록은 1 MiB 이하로 작성하세요.");
  const value = JSON.parse(raw);
  const prohibited = new Set(["__proto__", "prototype", "constructor"]);
  function check(data, rule, path, depth = 0) {
    const fail = message => { throw new Error(`${path} · ${message}`); };
    if (depth > 24) fail("데이터가 지나치게 깊습니다.");
    if (rule === false) fail("지원하지 않는 항목입니다.");
    if (rule === true) return;
    if (rule.$ref) {
      check(data, schema.$defs[rule.$ref.split("/").pop()], path, depth + 1);
      return;
    }
    if (rule.anyOf) {
      let detail;
      for (const alternative of rule.anyOf) {
        try {
          check(data, alternative, path, depth + 1);
          return;
        } catch (err) {
          if (!detail || err.message.length > detail.message.length) detail = err;
        }
      }
      throw detail;
    }
    if (rule.enum && !rule.enum.includes(data)) fail("허용 값: " + rule.enum.join(", "));
    switch (rule.type) {
      case "object": {
        if (!data || typeof data !== "object" || Array.isArray(data)) fail("객체가 필요합니다.");
        const keys = Object.keys(data);
        if (keys.length < (rule.minProperties ?? 0) || keys.length > (rule.maxProperties ?? 100)) fail("항목 수를 확인하세요.");
        for (const key of rule.required ?? []) {
          if (!Object.hasOwn(data, key)) fail(`'${key}'이(가) 필요합니다.`);
        }
        for (const key of keys) {
          if (prohibited.has(key)) fail("예약된 이름입니다.");
          if (rule.propertyNames?.pattern && !new RegExp(rule.propertyNames.pattern).test(key)) fail(`변수 이름 '${key}'을 확인하세요.`);
          const props = rule.properties ?? {};
          const child = Object.hasOwn(props, key) ? props[key] : rule.additionalProperties;
          check(data[key], child, path + "." + key, depth + 1);
        }
        break;
      }
      case "array":
        if (!Array.isArray(data)) fail("배열이 필요합니다.");
        if (data.length < (rule.minItems ?? 0) || data.length > (rule.maxItems ?? 5000)) fail("배열의 길이를 확인하세요.");
        data.forEach((item, index) => check(item, rule.items, path + "[" + index + "]", depth + 1));
        break;
      case "integer":
        if (!Number.isInteger(data)) fail("정수가 필요합니다.");
        // falls through
      case "number":
        if (!Number.isFinite(data) || data < (rule.minimum ?? -Infinity) || data > (rule.maximum ?? Infinity)) fail("숫자 범위를 확인하세요.");
        break;
      case "string":
        if (typeof data !== "string" || data.length < (rule.minLength ?? 0) || data.length > (rule.maxLength ?? 1000)) fail("텍스트 길이를 확인하세요.");
        if (rule.pattern && !new RegExp(rule.pattern).test(data)) fail("텍스트 형식을 확인하세요.");
        break;
      case "boolean":
        if (typeof data !== "boolean") fail("true 또는 false가 필요합니다.");
        break;
      case "null":
        if (data !== null) fail("null이 필요합니다.");
        break;
    }
  }
  check(value, schema, "JSON");
  return value;
}

const mathFunctions = new Map([
  ["abs", [1, 1, Math.abs]], ["sqrt", [1, 1, Math.sqrt]], ["ln", [1, 1, Math.log]],
  ["log10", [1, 1, Math.log10]], ["exp", [1, 1, Math.exp]], ["pow", [2, 2, Math.pow]],
  ["min", [1, 16, Math.min]], ["max", [1, 16, Math.max]], ["round", [1, 1, Math.round]],
  ["floor", [1, 1, Math.floor]], ["ceil", [1, 1, Math.ceil]],
]);
const mathBinary = new Map([
  ["+", [1, (a, b) => a + b]], ["-", [1, (a, b) => a - b]],
  ["*", [2, (a, b) => a * b]], ["/", [2, (a, b) => a / b]], ["%", [2, (a, b) => a % b]],
  ["^", [4, (a, b) => a ** b]],
]);

function compileFormula(source, allowedVariables) {
  const lexer = /\s*(?:(\d+(?:\.\d*)?|\.\d+)([eE][+-]?\d+)?|([A-Za-z_][A-Za-z_0-9]*)|([+*/%^-]|[(),]))/y;
  const tokens = [];
  source = source.trim();
  while (lexer.lastIndex < source.length) {
    const match = lexer.exec(source);
    if (!match || tokens.length >= 160) throw new Error("수식의 문자 또는 길이를 확인하세요.");
    tokens.push(match[1] ? Number(match[1] + (match[2] ?? "")) : match[3] ?? match[4]);
  }
  let at = 0;
  const expect = token => {
    if (tokens[at++] !== token) throw new Error(`'${token}'이(가) 필요합니다.`);
  };
  function expression(min, depth) {
    if (depth > 24) throw new Error("수식의 괄호나 연산이 너무 많습니다.");
    const token = tokens[at++];
    let value;
    if (Number.isFinite(token)) {
      value = () => token;
    } else if (token === "(") {
      value = expression(0, depth + 1);
      expect(")");
    } else if (token === "+" || token === "-") {
      const operand = expression(3, depth + 1);
      value = vars => (token === "-" ? -operand(vars) : operand(vars));
    } else if (mathFunctions.has(token) && tokens[at] === "(") {
      at++;
      const [minimum, maximum, call] = mathFunctions.get(token);
      const args = [];
      do {
        args.push(expression(0, depth + 1));
      } while (tokens[at] === "," && ++at);
      expect(")");
      if (args.length < minimum || args.length > maximum) throw new Error(`${token}의 인수를 확인하세요.`);
      value = vars => call(...args.map(arg => arg(vars)));
    } else if (allowedVariables.has(token)) {
      value = vars => vars[token];
    } else if (token === "pi" || token === "e") {
      value = () => token === "pi" ? Math.PI : Math.E;
    } else {
      throw new Error(`알 수 없는 변수 또는 연산 '${token ?? ""}'`);
    }
    while (mathBinary.has(tokens[at]) && mathBinary.get(tokens[at])[0] >= min) {
      const op = tokens[at++];
      const [precedence, calculate] = mathBinary.get(op);
      const left = value;
      const right = expression(precedence + (op === "^" ? 0 : 1), depth + 1);
      value = vars => calculate(left(vars), right(vars));
    }
    return value;
  }
  const calculate = expression(0, 0);
  if (at !== tokens.length) throw new Error("수식의 연산자와 괄호를 확인하세요.");
  return vars => {
    const value = calculate(vars);
    if (!Number.isFinite(value)) throw new Error("결과가 유한하지 않습니다. 입력값을 확인하세요.");
    return value;
  };
}

function calculatorConfig(raw, schema) {
  const config = validateReportJson(raw, schema);
  const names = new Set(Object.keys(config.variables));
  for (const [name, field] of Object.entries(config.variables)) {
    if (field.min > field.value || field.value > field.max || field.min >= field.max || (field.step ?? 1) <= 0) {
      throw new Error(`${name} · 최소값, 최대값, 기본값, 간격을 확인하세요.`);
    }
  }
  return { ...config, outputs: config.outputs.map(output => ({...output, calculate: compileFormula(output.expression, names)})) };
}

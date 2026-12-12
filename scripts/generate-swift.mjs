// Generate response types from the Rust contract. Requests are built by typed methods.
import { readFileSync, writeFileSync } from 'node:fs';
const defs = JSON.parse(readFileSync(new URL('../npm/protocol.schema.json', import.meta.url))).$defs;
const path = new URL('../Sources/AgentCLIMaintenance/Models.swift', import.meta.url);
const camel = key => key.replace(/[-_]([a-z])/g, (_, letter) => letter.toUpperCase());
const ref = value => value.$ref.split('/').at(-1);
const rename = name => name === 'Operation' ? 'MaintenanceOperation' : name;

function type(s) {
  if (s.$ref) return rename(ref(s));
  if (s.anyOf?.length === 2 && s.anyOf[1].type === 'null') return type(s.anyOf[0]) + '?';
  if (Array.isArray(s.type) && s.type.length === 2 && s.type[1] === 'null') return type({ ...s, type: s.type[0] }) + '?';
  if (s.type === 'array') return '[' + type(s.items) + ']';
  if (s.type === 'string') return 'String';
  if (s.type === 'boolean') return 'Bool';
  if (s.type === 'integer' && s.format === 'int32') return 'Int32';
  if (s.type === 'integer' && s.format === 'uint64') return 'UInt64';
  if (s.type === 'integer' && s.format === 'uint32') return 'UInt32';
  throw new Error('Unsupported Swift field ' + JSON.stringify(s));
}

// Preserve future string values without assigning them an existing meaning.
function strings(name, values) {
  return `public struct ${name}: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
${values.map(v => '    public static let ' + camel(v) + ' = Self(rawValue: ' + JSON.stringify(v) + ')').join('\n')}
}`;
}

function model(name, s) {
  if (s.enum) return strings(rename(name), s.enum);
  if (name === 'SemVer') return 'public typealias SemVer = String';
  if (name === 'RecoveryPlan') return ''; // Untagged union in Transport.swift.
  if (name === 'ProgressPhase') return strings(name, s.anyOf.flatMap(x => defs[ref(x)].enum));
  if (s.oneOf?.every(x => typeof x.const === 'string')) return strings(name, s.oneOf.map(x => x.const));
  let prefix = '';
  if (s.oneOf) {
    const variants = s.oneOf;
    const tag = Object.keys(variants[0].properties).find(k => variants.every(v => v.properties[k]?.const));
    if (!tag) throw new Error('Unsupported union ' + name);
    const discriminator = name + 'Tag';
    prefix = strings(discriminator, variants.map(v => v.properties[tag].const)) + '\n\n';
    const properties = Object.assign({}, ...variants.map(v => v.properties));
    properties[tag] = { $ref: discriminator };
    s = { properties, required: [tag] };
  }
  const fields = Object.entries(s.properties).map(([key, value]) => {
    const t = type(value);
    return '    public let ' + camel(key) + ': ' + t + (!s.required?.includes(key) && !t.endsWith('?') ? '?' : '');
  });
  return prefix + 'public struct ' + name + ': Decodable, Sendable {\n' + fields.join('\n') + '\n}';
}
const output = '// Generated from the Rust schema by scripts/generate-swift.mjs. Do not edit.\n\n' +
  Object.entries(defs).filter(([name]) => !['CommandRequest', 'TimeoutOptions'].includes(name))
    .map(([name, def]) => model(name, def)).filter(Boolean).join('\n\n') + '\n';
if (process.argv.includes('--check')) {
  if (readFileSync(path, 'utf8').replaceAll('\r\n', '\n') !== output) throw new Error('Regenerate Swift models');
} else writeFileSync(path, output);

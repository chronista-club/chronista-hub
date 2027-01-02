#!/usr/bin/env bun
/**
 * Validates ChronistaHub/Localizable.xcstrings against compiler-emitted
 * *.stringsdata artifacts and checks non-comment Swift sources for leftover Japanese.
 */

import { existsSync, readdirSync, readFileSync, realpathSync, statSync } from 'node:fs'
import { basename, extname, join, resolve } from 'node:path'

const ROOT = resolve(import.meta.dir, '..')
const SOURCE_DIR = join(ROOT, 'ChronistaHub')
const CATALOG_PATH = join(SOURCE_DIR, 'Localizable.xcstrings')
const OBJECTS_DIR = join(
  ROOT,
  'build/DerivedData/Build/Intermediates.noindex/ChronistaHub.build/Debug-iphonesimulator/ChronistaHubIOS.build/Objects-normal/arm64'
)
const OUTPUT_FILE_MAP = join(OBJECTS_DIR, 'ChronistaHubIOS-OutputFileMap.json')

const SPECIFIER_RE =
  /%%|%(?:(\d+)\$)?([#0\- +']*(?:\d+)?(?:\.\d+)?(?:hh|h|ll|l|z|t|j|q)?[diuoxXfFeEgGaAcCsSp@])|%/g
const JAPANESE_CHAR_RE = /[\u3040-\u30ff\u4e00-\u9fff]/
const TRANSLATABLE_CHAR_RE = /[A-Za-z\u3040-\u30ff\u4e00-\u9fff]/

type LangEntry = {
  stringUnit?: { state?: string; value?: string }
  variations?: { plural?: Record<string, { stringUnit?: { state?: string; value?: string } }> }
}

type CatalogDoc = {
  sourceLanguage?: string
  strings?: Record<
    string,
    {
      extractionState?: string
      shouldTranslate?: boolean
      localizations?: Record<string, LangEntry>
    }
  >
}

type ParsedSpec = { pos: number | null; type: string }

function parseSpecifiers(text: string): ParsedSpec[] | null {
  const out: ParsedSpec[] = []
  SPECIFIER_RE.lastIndex = 0
  for (const m of text.matchAll(SPECIFIER_RE)) {
    if (m[0] === '%%') continue
    if (m[0] === '%') return null
    out.push({ pos: m[1] ? Number(m[1]) : null, type: m[2] })
  }
  return out
}

export function sameSpecifiers(key: string, value: string): boolean {
  const kSpecs = parseSpecifiers(key)
  const vSpecs = parseSpecifiers(value)
  if (kSpecs === null || vSpecs === null) return false
  if (kSpecs.length === 0 && vSpecs.length === 0) return true

  let keyByPos: string[]
  if (kSpecs.some(s => s.pos !== null)) {
    if (kSpecs.some(s => s.pos === null)) return false
    const map = new Map<number, string>()
    for (const s of kSpecs) {
      if (s.pos! < 1 || map.has(s.pos!)) return false
      map.set(s.pos!, s.type)
    }
    keyByPos = []
    for (let i = 1; i <= map.size; i += 1) {
      const t = map.get(i)
      if (!t) return false
      keyByPos.push(t)
    }
  } else {
    keyByPos = kSpecs.map(s => s.type)
  }

  const hasPos = vSpecs.some(s => s.pos !== null)
  const hasNonPos = vSpecs.some(s => s.pos === null)
  if (hasPos && hasNonPos) return false
  if (vSpecs.length !== keyByPos.length) return false

  if (hasPos) {
    const seen = new Set<number>()
    for (const s of vSpecs) {
      const p = s.pos!
      if (p < 1 || p > keyByPos.length || seen.has(p) || s.type !== keyByPos[p - 1]) return false
      seen.add(p)
    }
    return seen.size === keyByPos.length
  }
  return vSpecs.every((s, i) => s.type === keyByPos[i])
}

function isTranslatableKey(key: string): boolean {
  const stripped = key.replace(SPECIFIER_RE, m => (m === '%%' ? '%' : ''))
  return TRANSLATABLE_CHAR_RE.test(stripped)
}

function collectUnits(entry: LangEntry | undefined): Array<{ state?: string; value?: string }> {
  if (!entry) return []
  if (entry.stringUnit) return [entry.stringUnit]
  const plural = entry.variations?.plural
  if (!plural) return []
  return Object.values(plural).map(b => b.stringUnit ?? {})
}

function walkSwiftFiles(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name)
    if (entry.isDirectory()) {
      if (entry.name === 'Generated') continue
      walkSwiftFiles(full, out)
    } else if (entry.isFile() && entry.name.endsWith('.swift')) {
      out.push(full)
    }
  }
  return out
}

export function stripComments(source: string): string {
  let out = ''
  let i = 0
  while (i < source.length) {
    const c = source[i]
    const n = source[i + 1]
    if (c === '/' && n === '/') {
      while (i < source.length && source[i] !== '\n') i += 1
    } else if (c === '/' && n === '*') {
      i += 2
      while (i < source.length && !(source[i] === '*' && source[i + 1] === '/')) {
        if (source[i] === '\n') out += '\n'
        i += 1
      }
      i += 2
    } else if (source.startsWith('"""', i)) {
      out += '"""'
      i += 3
      while (i < source.length && !source.startsWith('"""', i)) {
        if (source[i] === '\\' && i + 1 < source.length) {
          out += source[i] + source[i + 1]
          i += 2
        } else {
          out += source[i]
          i += 1
        }
      }
      if (source.startsWith('"""', i)) {
        out += '"""'
        i += 3
      }
    } else if (c === '"') {
      out += c
      i += 1
      while (i < source.length && source[i] !== '"' && source[i] !== '\n') {
        if (source[i] === '\\' && i + 1 < source.length) {
          out += source[i] + source[i + 1]
          i += 2
        } else {
          out += source[i]
          i += 1
        }
      }
      if (i < source.length && source[i] === '"') {
        out += '"'
        i += 1
      }
    } else {
      out += c
      i += 1
    }
  }
  return out
}

export function validateCatalog(
  catalog: CatalogDoc,
  specSourcesByKey?: Map<string, Set<string>>
): string[] {
  const problems: string[] = []
  if (catalog.sourceLanguage !== 'en') {
    problems.push(`Localizable.xcstrings: sourceLanguage must be 'en' (got '${String(catalog.sourceLanguage)}')`)
  }

  for (const [key, entry] of Object.entries(catalog.strings ?? {})) {
    if (entry.extractionState === 'stale') {
      problems.push(`stale catalog key: ${JSON.stringify(key)}`)
      continue
    }
    if (entry.shouldTranslate === false) continue
    const specSources = [...(specSourcesByKey?.get(key) ?? [key])]
    const jaUnits = collectUnits(entry.localizations?.ja)
    if (jaUnits.length === 0 || jaUnits.some(u => !String(u.value ?? '').trim())) {
      problems.push(`missing ja translation: ${JSON.stringify(key)}`)
      continue
    }
    for (const unit of jaUnits) {
      if (unit.state !== 'translated') {
        problems.push(`ja state is '${String(unit.state)}' (expected 'translated'): ${JSON.stringify(key)}`)
      }
      if (!specSources.every(src => sameSpecifiers(src, String(unit.value ?? '')))) {
        problems.push(`format specifier mismatch: ${JSON.stringify(key)} -> ${JSON.stringify(unit.value)}`)
      }
    }
    if (entry.localizations?.en) {
      const enUnits = collectUnits(entry.localizations.en)
      if (enUnits.length === 0 || enUnits.some(u => !String(u.value ?? '').trim())) {
        problems.push(`empty en localization: ${JSON.stringify(key)}`)
        continue
      }
      for (const unit of enUnits) {
        if (unit.state !== 'translated') {
          problems.push(`en state is '${String(unit.state)}' (expected 'translated'): ${JSON.stringify(key)}`)
        }
        if (!specSources.every(src => sameSpecifiers(src, String(unit.value ?? '')))) {
          problems.push(`en format specifier mismatch: ${JSON.stringify(key)} -> ${JSON.stringify(unit.value)}`)
        }
      }
    }
  }
  return problems
}

function main(): void {
  const problems: string[] = []
  if (!existsSync(CATALOG_PATH)) throw new Error(`Missing catalog: ${CATALOG_PATH}`)
  if (!existsSync(OUTPUT_FILE_MAP)) {
    throw new Error(`Missing OutputFileMap: ${OUTPUT_FILE_MAP} (run xcodebuild first)`)
  }

  const catalog = JSON.parse(readFileSync(CATALOG_PATH, 'utf8')) as CatalogDoc
  const strings = catalog.strings ?? {}

  const ofm = JSON.parse(readFileSync(OUTPUT_FILE_MAP, 'utf8')) as Record<string, { object?: string }>
  const swiftFiles = walkSwiftFiles(SOURCE_DIR)
  const realMap = new Map<string, string>()
  for (const [src, meta] of Object.entries(ofm)) {
    if (src && meta.object) {
      try {
        realMap.set(realpathSync(src), meta.object)
      } catch {
        // Ignore stale paths
      }
    }
  }

  const extractedKeys = new Set<string>()
  const allExtractedKeys = new Set<string>()
  const extractedSpecSources = new Map<string, Set<string>>()
  for (const swiftPath of swiftFiles) {
    const obj = realMap.get(realpathSync(swiftPath))
    if (!obj) {
      problems.push(`Swift file missing from OutputFileMap: ${basename(swiftPath)}`)
      continue
    }
    const sdPath = `${obj.slice(0, -extname(obj).length)}.stringsdata`
    if (!existsSync(sdPath)) {
      problems.push(`missing .stringsdata for ${basename(swiftPath)} (check SWIFT_EMIT_LOC_STRINGS=YES)`)
      continue
    }
    // Swift skips rewriting .stringsdata when incremental recompilation leaves extracted strings unchanged.
    const latestArtifactMs = Math.max(
      statSync(sdPath).mtimeMs,
      existsSync(obj) ? statSync(obj).mtimeMs : 0
    )
    if (latestArtifactMs + 1 < statSync(swiftPath).mtimeMs) {
      problems.push(`stale .stringsdata for ${basename(swiftPath)} (re-run xcodebuild)`)
      continue
    }
    const sd = JSON.parse(readFileSync(sdPath, 'utf8')) as {
      tables?: Record<string, Array<{ key?: string; value?: string; values?: string[] }>>
    }
    for (const entry of sd.tables?.Localizable ?? []) {
      const candidates = Array.isArray(entry.values) && entry.values.length > 0
        ? entry.values
        : entry.key !== undefined ? [String(entry.key)] : []
      const explicitValue = !Array.isArray(entry.values) && typeof entry.value === 'string'
        ? entry.value
        : undefined
      for (const key of candidates) {
        allExtractedKeys.add(key)
        if (isTranslatableKey(key)) extractedKeys.add(key)
        let bucket = extractedSpecSources.get(key)
        if (!bucket) {
          bucket = new Set<string>()
          extractedSpecSources.set(key, bucket)
        }
        bucket.add(explicitValue ?? key)
      }
    }

    const code = stripComments(readFileSync(swiftPath, 'utf8'))
    const lines = code.split('\n')
    for (let i = 0; i < lines.length; i += 1) {
      if (JAPANESE_CHAR_RE.test(lines[i])) {
        problems.push(`leftover Japanese in code: ${basename(swiftPath)}:${i + 1}: ${lines[i].trim()}`)
      }
    }
  }

  problems.push(...validateCatalog(catalog, extractedSpecSources))

  for (const key of extractedKeys) {
    if (!(key in strings)) {
      problems.push(`missing from Localizable.xcstrings: ${JSON.stringify(key)}`)
    }
  }
  for (const key of Object.keys(strings)) {
    if (!allExtractedKeys.has(key)) {
      problems.push(`unused key in Localizable.xcstrings: ${JSON.stringify(key)}`)
    }
  }

  if (problems.length > 0) {
    console.error(`check-localization: FAILED (${problems.length} issue(s))`)
    for (const p of problems) console.error(`  - ${p}`)
    process.exit(1)
  }
  console.log(`check-localization: OK (${extractedKeys.size} keys verified across ${swiftFiles.length} Swift files)`)
}

if (import.meta.main) {
  main()
}

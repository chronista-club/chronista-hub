import { describe, expect, test } from 'bun:test'
import { sameSpecifiers, stripComments, validateCatalog } from './check-localization'

describe('sameSpecifiers', () => {
  test('accepts matching sequential specifiers and escaped percent', () => {
    expect(sameSpecifiers('%@, %@', '%@、%@')).toBe(true)
    expect(sameSpecifiers('%u people', '%u 人')).toBe(true)
    expect(sameSpecifiers('100%% ready', '100%% 準備完了')).toBe(true)
  })

  test('accepts valid positional reordering', () => {
    expect(sameSpecifiers('%@, %@', '%2$@ %1$@')).toBe(true)
    expect(sameSpecifiers('%@ has %lld', '%2$lld 件 %1$@')).toBe(true)
  })

  test('rejects swapped types, duplicate indices, out-of-range, mixed, and length mismatch', () => {
    expect(sameSpecifiers('%@ has %lld', '%1$lld 件 %2$@')).toBe(false)
    expect(sameSpecifiers('%@, %@', '%1$@、%1$@')).toBe(false)
    expect(sameSpecifiers('%@, %@', '%1$@、%3$@')).toBe(false)
    expect(sameSpecifiers('%@, %@', '%1$@、%@')).toBe(false)
    expect(sameSpecifiers('%@ (%lld)', '%@')).toBe(false)
  })

  test('accepts standard printf specifiers and rejects extra or unrecognized percent sequences', () => {
    expect(sameSpecifiers('%i items', '%i 件')).toBe(true)
    expect(sameSpecifiers('%u people', '%u 人 %i')).toBe(false)
    expect(sameSpecifiers('%u people', '%u 人 %2$i')).toBe(false)
    expect(sameSpecifiers('%u people', '%u 人 %q')).toBe(false)
    expect(sameSpecifiers('%u people', '%u 人 %')).toBe(false)
  })
})

describe('stripComments', () => {
  test('strips single-line and multiline comments while preserving line count', () => {
    const src = 'let a = 1 // 日本語コメント\n/* 複数行\nコメント */\nlet b = 2\n'
    const stripped = stripComments(src)
    expect(stripped).not.toContain('日本語コメント')
    expect(stripped).not.toContain('複数行')
    expect(stripped).toContain('let a = 1')
    expect(stripped).toContain('let b = 2')
    expect(stripped.split('\n').length).toBe(src.split('\n').length)
  })

  test('preserves URLs and Japanese text inside string literals while stripping trailing comment', () => {
    const src = 'let u = "https://example.com" // コメント\nlet j = "https://x.test 日本語"\n'
    const stripped = stripComments(src)
    expect(stripped).toContain('https://example.com')
    expect(stripped).toContain('日本語')
    expect(stripped).not.toContain('コメント')
  })
})

describe('validateCatalog', () => {
  test('rejects en and ja drifting together from compiler-extracted key specifiers', () => {
    const catalog = {
      sourceLanguage: 'en',
      strings: {
        '%u people': {
          localizations: {
            en: { stringUnit: { state: 'translated', value: '%lld people' } },
            ja: { stringUnit: { state: 'translated', value: '%lld 人' } },
          },
        },
      },
    }
    expect(validateCatalog(catalog).length).toBeGreaterThanOrEqual(2)
    expect(
      validateCatalog(catalog, new Map([['%u people', new Set(['%u people'])]])).length
    ).toBeGreaterThanOrEqual(2)
  })

  test('checks explicit defaultValue specifier oracle for identifier keys', () => {
    const specSources = new Map([['field.count', new Set(['%lld fields'])]])
    expect(
      validateCatalog(
        {
          sourceLanguage: 'en',
          strings: {
            'field.count': {
              localizations: {
                en: { stringUnit: { state: 'translated', value: '%lld fields' } },
                ja: { stringUnit: { state: 'translated', value: '%lld 件' } },
              },
            },
          },
        },
        specSources
      )
    ).toEqual([])
    expect(
      validateCatalog(
        {
          sourceLanguage: 'en',
          strings: {
            'field.count': {
              localizations: {
                en: { stringUnit: { state: 'translated', value: '%lld fields' } },
                ja: { stringUnit: { state: 'translated', value: '%u 件' } },
              },
            },
          },
        },
        specSources
      ).length
    ).toBe(1)
    expect(
      validateCatalog(
        {
          sourceLanguage: 'en',
          strings: {
            'field.count': {
              localizations: {
                en: { stringUnit: { state: 'translated', value: '%u fields' } },
                ja: { stringUnit: { state: 'translated', value: '%lld 件' } },
              },
            },
          },
        },
        specSources
      ).length
    ).toBe(1)
  })
})

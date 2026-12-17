import { describe, expect, it } from 'vitest'
import {
  findStartTagsByAttr,
  getStartTagAttr,
  hasStartTagAttr,
  parseStartTagAttributes,
} from './ssrHtmlHelpers'

describe('ssrHtmlHelpers', () => {
  it('ignores start tags inside HTML comments while preserving real tags containing comment-like attribute values', () => {
    const commentedOnly = '<!--<button data-testid="x" disabled>cancel</button>-->'
    expect(findStartTagsByAttr(commentedOnly, 'data-testid', 'x', 'button')).toEqual([])

    const unclosedComment = '<!-- <button data-testid="x" disabled>cancel</button>'
    expect(findStartTagsByAttr(unclosedComment, 'data-testid', 'x', 'button')).toEqual([])

    const mixedHtml =
      '<!--<button data-testid="x" disabled>ghost</button>--><button title="<!-- keep -->" data-testid="x">real</button>'
    const matches = findStartTagsByAttr(mixedHtml, 'data-testid', 'x', 'button')
    expect(matches).toHaveLength(1)
    expect(getStartTagAttr(matches[0], 'title')).toBe('<!-- keep -->')
    expect(hasStartTagAttr(matches[0], 'disabled')).toBe(false)
  })

  it('parses full attribute names on token boundaries without matching suffixes inside other attributes', () => {
    // Positive cases for standalone disabled attribute (any order / boolean or valued)
    expect(hasStartTagAttr('<button disabled data-testid="x">', 'disabled')).toBe(true)
    expect(hasStartTagAttr('<button data-testid="x" disabled>', 'disabled')).toBe(true)
    expect(hasStartTagAttr('<button data-testid="x" disabled="">', 'disabled')).toBe(true)
    expect(hasStartTagAttr('<button data-testid="x" DISABLED="disabled">', 'disabled')).toBe(true)

    // Negative cases: prefixes, numeric/symbol-prefixed names, aria/data attributes, and class utilities
    const negativeTag =
      '<button data-testid="x" 1disabled="abc" @disabled aria-disabled="true" data-disabled="true" class="disabled:opacity-50">'
    expect(hasStartTagAttr(negativeTag, 'disabled')).toBe(false)

    const attrs = parseStartTagAttributes(negativeTag)
    expect(attrs.get('data-testid')).toBe('x')
    expect(attrs.get('1disabled')).toBe('abc')
    expect(attrs.get('@disabled')).toBe(true)
    expect(attrs.get('aria-disabled')).toBe('true')
    expect(attrs.get('data-disabled')).toBe('true')
    expect(attrs.get('class')).toBe('disabled:opacity-50')
    expect(attrs.has('disabled')).toBe(false)
  })
})

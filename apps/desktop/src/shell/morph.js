// Zero-dependency DOM morpher for instant, flicker-free shell updates.
// Preserves unchanged node identity, [data-live] React roots, and focused form inputs.

const KEY_ATTRS = ['id', 'data-job', 'data-todo', 'data-room-task', 'data-key']

function nodeKey(node) {
  if (!node || node.nodeType !== 1) return ''
  for (const attr of KEY_ATTRS) {
    const val = node.getAttribute(attr)
    if (val) return `${node.tagName}:${attr}=${val}`
  }
  return ''
}

function isLiveRoot(node) {
  return node && node.nodeType === 1 && node.hasAttribute('data-live')
}

function syncAttributes(fromEl, toEl) {
  const toAttrs = toEl.attributes
  for (let i = 0; i < toAttrs.length; i++) {
    const {name, value} = toAttrs[i]
    if (fromEl.getAttribute(name) !== value) {
      fromEl.setAttribute(name, value)
    }
  }
  const fromAttrs = fromEl.attributes
  for (let i = fromAttrs.length - 1; i >= 0; i--) {
    const name = fromAttrs[i].name
    if (!toEl.hasAttribute(name)) {
      fromEl.removeAttribute(name)
    }
  }
}

function syncFormState(fromEl, toEl) {
  const tag = fromEl.tagName
  if (tag !== 'INPUT' && tag !== 'TEXTAREA' && tag !== 'SELECT') return
  const focused = document.activeElement === fromEl
  const controlled = fromEl.hasAttribute('data-focus')
  if (tag === 'INPUT') {
    const type = (fromEl.getAttribute('type') || 'text').toLowerCase()
    if (type === 'checkbox' || type === 'radio') {
      const wantChecked = toEl.hasAttribute('checked')
      if (fromEl.checked !== wantChecked) fromEl.checked = wantChecked
      return
    }
    if (!focused || controlled) {
      const wantValue = toEl.getAttribute('value') ?? ''
      if (fromEl.value !== wantValue) fromEl.value = wantValue
    }
    return
  }
  if (tag === 'TEXTAREA') {
    if (!focused || controlled) {
      const wantValue = toEl.value ?? toEl.textContent ?? ''
      if (fromEl.value !== wantValue) fromEl.value = wantValue
    }
    return
  }
}

function syncSelectState(fromEl, toEl) {
  if (fromEl.tagName === 'SELECT' && document.activeElement !== fromEl) {
    const wantVal = toEl.value
    if (fromEl.value !== wantVal) fromEl.value = wantVal
  }
}

function isManagedMount(node) {
  return Boolean(
    node &&
    node.nodeType === 1 &&
    (node.hasAttribute('data-page-here') || node.classList?.contains('page-surface'))
  )
}

function containsProtected(el) {
  if (!el || el.nodeType !== 1) return false
  if (isLiveRoot(el) || isManagedMount(el) || el === document.activeElement) return true
  if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT') return true
  if (el.querySelector?.('[data-live], [data-page-here], .page-surface, input, textarea, select')) return true
  const active = document.activeElement
  return Boolean(active && el.contains(active))
}

function morphElement(fromEl, toEl) {
  // Preserve mounted React roots in place — only sync host attributes.
  if (isLiveRoot(fromEl) && isLiveRoot(toEl)) {
    syncAttributes(fromEl, toEl)
    return
  }
  if (!containsProtected(fromEl) && !containsProtected(toEl) && fromEl.isEqualNode(toEl)) {
    return
  }
  syncAttributes(fromEl, toEl)
  syncFormState(fromEl, toEl)
  // Do not overwrite live children of a focused textarea/input.
  if (fromEl.tagName === 'TEXTAREA' && document.activeElement === fromEl) return
  morphChildren(fromEl, toEl)
  // Sync <select>.value AFTER morphing its <option> children so new options exist first.
  syncSelectState(fromEl, toEl)
}

export function morphChildren(fromParent, toParent) {
  const toNodes = [...toParent.childNodes]
  const keyedOld = new Map()
  for (const child of fromParent.childNodes) {
    const key = nodeKey(child)
    if (key && !keyedOld.has(key)) keyedOld.set(key, child)
  }

  let cursor = fromParent.firstChild
  for (const toNode of toNodes) {
    const key = nodeKey(toNode)
    let matched = null

    if (key && keyedOld.has(key)) {
      const candidate = keyedOld.get(key)
      keyedOld.delete(key)
      if (isLiveRoot(candidate) === isLiveRoot(toNode) && !isManagedMount(candidate) && !isManagedMount(toNode)) {
        matched = candidate
        if (matched !== cursor) {
          fromParent.insertBefore(matched, cursor)
        } else {
          cursor = cursor.nextSibling
        }
      }
    } else {
      // Skip past any keyed old node at cursor that belongs to a later incoming sibling.
      while (cursor && nodeKey(cursor) && keyedOld.get(nodeKey(cursor)) === cursor) {
        const k = nodeKey(cursor)
        const neededLater = toNodes.some(n => n !== toNode && nodeKey(n) === k)
        if (!neededLater) break
        cursor = cursor.nextSibling
      }
      if (
        cursor &&
        cursor.nodeType === toNode.nodeType &&
        (toNode.nodeType !== 1 ||
          (cursor.tagName === toNode.tagName &&
            isLiveRoot(cursor) === isLiveRoot(toNode) &&
            !isManagedMount(cursor) &&
            !isManagedMount(toNode)))
      ) {
        // Avoid accidentally morphing an element with a different key into an unkeyed sibling.
        const cursorKey = nodeKey(cursor)
        if (!cursorKey || !key) {
          matched = cursor
          cursor = cursor.nextSibling
        }
      }
    }

    if (!matched) {
      fromParent.insertBefore(toNode.cloneNode(true), cursor)
      continue
    }

    if (matched.nodeType === 3 || matched.nodeType === 8) {
      if (matched.nodeValue !== toNode.nodeValue) {
        matched.nodeValue = toNode.nodeValue
      }
    } else if (matched.nodeType === 1) {
      morphElement(matched, toNode)
    }
  }

  // Remove any leftover trailing old nodes.
  while (cursor) {
    const next = cursor.nextSibling
    cursor.remove()
    cursor = next
  }
}

// Runs inside a page of an agent's own browser, once for each step. It returns plain data and keeps
// only the list of the last look, so that a number still names the same control. Everything it reads
// is the page's word and is treated as data.
(request) => {
  const TEXT = 5000, ITEMS = 100, NAME = 120, VALUE = 300, OPTIONS = 40, FIELDS = 60, SENT = 2000
  const clip = (text, most) => {
    const clean = String(text ?? '').replace(/\s+/g, ' ').trim()
    return clean.length > most ? clean.slice(0, most) + '…' : clean
  }
  const laidOut = document.documentElement.getClientRects().length > 0
  const hidden = (el) => {
    for (let at = el; at && at.nodeType === 1; at = at.parentElement) {
      if (at.hasAttribute('hidden') || at.hasAttribute('inert') || at.getAttribute('aria-hidden') === 'true') return true
      const style = getComputedStyle(at)
      if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return true
    }
    return laidOut && !el.getClientRects().length
  }
  const type = (el) => (el.getAttribute('type') || '').toLowerCase()
  const kindOf = (el) => {
    const tag = el.tagName, role = el.getAttribute('role')
    if (tag === 'A' || role === 'link') return 'link'
    if (tag === 'SELECT') return 'choice'
    if (tag === 'TEXTAREA' || el.isContentEditable || el.getAttribute('contenteditable') === 'true') return 'field'
    if (tag === 'INPUT') {
      if (type(el) === 'checkbox' || type(el) === 'radio') return type(el) === 'radio' ? 'radio' : 'checkbox'
      return ['button', 'submit', 'reset', 'image', 'file'].includes(type(el)) ? 'button' : 'field'
    }
    if (role === 'checkbox' || role === 'radio' || role === 'switch') return role === 'radio' ? 'radio' : 'checkbox'
    return 'button'
  }
  const words = (el) => {
    let out = ''
    for (const node of el.childNodes) {
      if (node.nodeType === 3) out += node.textContent
      else if (node.nodeType === 1 && !hidden(node) && !['SCRIPT', 'STYLE', 'SELECT', 'TEXTAREA'].includes(node.tagName))
        out += node.tagName === 'IMG' ? node.getAttribute('alt') || '' : ' ' + words(node) + ' '
    }
    return out
  }
  // The page's own accessible name, roughly in the order a screen reader takes it.
  const nameOf = (el) => {
    const by = (el.getAttribute('aria-labelledby') || '').split(/\s+/)
      .map((id) => id && document.getElementById(id)?.textContent).filter(Boolean).join(' ')
    const labels = el.labels ? [...el.labels].map(words).join(' ') : ''
    const own = ['BUTTON', 'A'].includes(el.tagName) || el.hasAttribute('role') ? words(el) : ''
    const buttonValue = ['submit', 'button', 'reset'].includes(type(el)) && el.tagName === 'INPUT'
      ? el.value || (type(el) === 'submit' ? 'Submit' : '') : ''
    const found = [by, el.getAttribute('aria-label'), labels, own, buttonValue, el.getAttribute('alt'),
      el.getAttribute('placeholder'), el.getAttribute('title'), el.getAttribute('name')]
      .find((text) => text && text.trim())
    return clip(found, NAME)
  }
  const SECRET = /pass ?word|passcode|mot de passe|\bpin\b|cvv|cvc|card ?number|num[eé]ro de carte|credit ?card|iban|account ?number|routing ?number|sort ?code|security ?code|verification ?code|one[- ]time|\botp\b|2fa/i
  // A one-time code often says only that it is a code, or takes a few digits and nothing else.
  const CODE = /\b\d ?(digit|chiffres)\b.*\bcode\b|\bcode\b.*\b\d ?(digit|chiffres)\b|\bcode\b.*(sms|texted|we sent|v[eé]rification)/i
  const POSTAL = /\bzip\b|postal|post ?code/i
  const secret = (el) => {
    if (el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA') return false
    const auto = (el.getAttribute('autocomplete') || '').toLowerCase()
    const names = [nameOf(el), el.getAttribute('name'), el.id].map((name) => String(name || '').replace(/[_-]+/g, ' '))
    const all = names.join(' ')
    const most = Number(el.getAttribute('maxlength'))
    const digits = el.getAttribute('inputmode') === 'numeric' && most >= 4 && most <= 8
    return type(el) === 'password' || /cc-|one-time-code|password/.test(auto) || SECRET.test(all) ||
      !POSTAL.test(all) && (CODE.test(all) || digits || names.some((name) => /^code$/i.test(name.trim())))
  }
  const valueOf = (el) => el.tagName === 'SELECT'
    ? [...el.selectedOptions].map((option) => option.label || option.textContent).join(', ')
    : el.isContentEditable ? el.textContent : el.value
  const submits = (el) => !!el.form && ((el.tagName === 'BUTTON' && !['button', 'reset'].includes(type(el))) ||
    (el.tagName === 'INPUT' && ['submit', 'image'].includes(type(el))))
  // What the eye reads on a control, which need not be what it is called.
  const shownOf = (el) => {
    if (el.tagName === 'INPUT') {
      if (type(el) === 'image') return clip(el.getAttribute('alt'), NAME)
      return ['submit', 'button', 'reset'].includes(type(el)) ? clip(el.value || (type(el) === 'submit' ? 'Submit' : ''), NAME) : ''
    }
    return ['SELECT', 'TEXTAREA'].includes(el.tagName) || el.isContentEditable ? '' : clip(words(el), NAME)
  }
  // A control may be named like one of its form's properties and stand in front of it.
  const controlsOf = (form) => Object.getOwnPropertyDescriptor(HTMLFormElement.prototype, 'elements').get.call(form)
  const goesTo = (form) => {
    const action = Element.prototype.getAttribute.call(form, 'action')
    try {
      return new URL(action || location.href, document.baseURI).href
    } catch {
      return String(action)
    }
  }
  // A list shows one thing and may send another.
  const sentAs = (field) => field.tagName !== 'SELECT' ? String(valueOf(field) ?? '') : [...field.selectedOptions].map((option) => {
    const label = clip(option.label || option.textContent, VALUE)
    return option.value === label ? label : `${label} (sends ${option.value})`
  }).join(', ')
  // Every value the form would send, with the pressed button's own.
  const sent = (el) => {
    const out = []
    for (const field of controlsOf(el.form)) {
      const name = field.getAttribute('name')
      const mine = field === el
      if (!name || field.disabled || field.tagName === 'FIELDSET') continue
      if (['checkbox', 'radio'].includes(type(field)) && !field.checked) continue
      if (!mine && ['submit', 'button', 'reset', 'image'].includes(type(field))) continue
      if (field.tagName === 'BUTTON' && !mine) continue
      const label = type(field) === 'hidden' ? name : nameOf(field) || name
      const value = secret(field) ? (field.value ? '(filled in, not read)' : '') : sentAs(field)
      if (field.files) out.push({ name: clip(label, NAME), value: '(a file)', hidden: false })
      else out.push({ name: clip(label, NAME), value, hidden: type(field) === 'hidden' })
    }
    return out
  }
  const describe = (el) => {
    const kind = kindOf(el)
    const item = { kind, name: nameOf(el), shown: shownOf(el), href: '', sends: submits(el), disabled: !!el.disabled, form: [] }
    item.dialog = !!el.closest('dialog,[role=dialog],[role=alertdialog]')
    if (kind === 'link') {
      item.href = el.href || el.getAttribute('href') || ''
      // Only a real link, with no script and no other role of its own, just leads somewhere.
      item.scripted = el.tagName !== 'A' || el.hasAttribute('onclick') || !!el.onclick ||
        !['link', null].includes(el.getAttribute('role'))
    }
    if (kind === 'field' || kind === 'choice') {
      item.secret = secret(el)
      item.value = item.secret ? '' : clip(valueOf(el), VALUE)
      item.input = type(el)
    }
    if (kind === 'choice') item.options = [...el.options].slice(0, OPTIONS).map((o) => clip(o.label || o.textContent, 80))
    if (kind === 'checkbox' || kind === 'radio') item.checked = !!(el.checked ?? el.getAttribute('aria-checked') === 'true')
    if (item.sends) {
      const all = sent(el)
      // A card has to show everything, so a larger form is for the person to send.
      item.tooMuch = all.length > FIELDS || all.some((field) => field.value.length > SENT)
      item.form = item.tooMuch ? [] : all
      item.href = el.hasAttribute('formaction') ? el.formAction : goesTo(el.form)
    }
    item.sig = JSON.stringify([kind, item.name, item.shown, item.dialog, item.href, item.scripted, item.sends, item.form])
    return item
  }
  const controls = 'a[href],button,input:not([type=hidden]),select,textarea,summary,[contenteditable=true],' +
    '[role=button],[role=link],[role=checkbox],[role=radio],[role=switch],[role=tab],[role=menuitem],[onclick]'

  // A new document has no mark, which is how a finished move is told from the old page.
  if (request.op === 'mark') {
    window.__mercuryOld = true
    return { ok: true, url: location.href }
  }
  if (request.op === 'look') {
    const found = [...document.querySelectorAll(controls)].filter((el) => !hidden(el))
    window.__mercuryItems = found.slice(0, ITEMS)
    const body = document.body
    const text = body ? words(body).replace(/\s+/g, ' ').trim() : ''
    return {
      ok: true,
      url: location.href,
      old: !!window.__mercuryOld,
      title: clip(document.title, NAME),
      loading: document.readyState === 'loading',
      signIn: [...document.querySelectorAll('input[type=password],input[autocomplete=one-time-code]')].some((el) => !hidden(el)),
      text: text.slice(0, TEXT),
      more: text.length > TEXT || found.length > ITEMS,
      items: window.__mercuryItems.map(describe),
    }
  }
  if (request.op === 'scroll') {
    const before = window.scrollY
    window.scrollBy(0, (request.down ? 1 : -1) * Math.round((window.innerHeight || 700) * 0.85))
    return { ok: true, moved: window.scrollY !== before }
  }
  if (request.op === 'back') {
    if (history.length < 2) return { ok: false, why: 'There is no earlier page.' }
    history.back()
    return { ok: true }
  }

  const fail = (why) => ({ ok: false, why })
  // A page may send a form as soon as something in it changes. That would leave without a card, so it
  // is held back while the control is used. What a page sends later, on a timer, is not caught.
  const unsent = (use) => {
    const form = HTMLFormElement.prototype, own = { submit: form.submit, requestSubmit: form.requestSubmit }
    let stopped = false
    const stop = () => { stopped = true }
    const hold = (event) => { event.preventDefault(); event.stopImmediatePropagation(); stop() }
    Object.assign(form, { submit: stop, requestSubmit: stop })
    window.addEventListener('submit', hold, true)
    try {
      use()
    } finally {
      window.removeEventListener('submit', hold, true)
      Object.assign(form, own)
    }
    return stopped
  }
  const HELD = 'This would have sent the form at once, so nothing was sent. Ask the person to do this step in the browser.'
  const el = window.__mercuryItems?.[request.n - 1]
  if (!el || !el.isConnected || hidden(el)) return fail('The page changed. Look at it again.')
  if (describe(el).sig !== request.sig) return fail('The control or what it would send changed. Look at the page again.')
  if (el.disabled || el.getAttribute('aria-disabled') === 'true') return fail('This control is switched off on the page.')
  el.scrollIntoView?.({ block: 'center' })
  if (laidOut && document.elementFromPoint) {
    const box = el.getBoundingClientRect()
    const top = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2)
    if (top && top !== el && !el.contains(top) && !top.contains(el) && !(el.labels && [...el.labels].some((l) => l.contains(top))))
      return fail('Something on the page covers this control, so it was not reached.')
  }
  if (request.op === 'press') {
    if (type(el) === 'file') return fail('Uploading files is switched off.')
    let reached = false
    const hear = () => { reached = true }
    el.addEventListener('click', hear, { capture: true, once: true })
    // A button may send its form by script. A box, a choice or a link is not expected to send anything.
    const stopped = ['checkbox', 'radio', 'link'].includes(kindOf(el)) ? unsent(() => el.click()) : (el.click(), false)
    el.removeEventListener('click', hear, { capture: true })
    if (stopped) return fail(HELD)
    return reached ? { ok: true } : fail('The press did not reach the page.')
  }
  if (secret(el)) return fail('Mercury never types passwords, codes, card or bank numbers.')
  const changed = () => {
    el.dispatchEvent(new Event('input', { bubbles: true }))
    el.dispatchEvent(new Event('change', { bubbles: true }))
  }
  if (request.op === 'choose') {
    if (el.tagName !== 'SELECT') return fail('This is not a list of choices.')
    const wanted = request.option.trim().toLowerCase()
    const option = [...el.options].find((o) => (o.label || o.textContent).trim().toLowerCase() === wanted)
    if (!option || option.disabled) return fail('That choice is not in the list.')
    return unsent(() => {
      el.value = option.value
      changed()
    }) ? fail(HELD) : { ok: true }
  }
  if (kindOf(el) !== 'field' || el.readOnly) return fail('Nothing can be typed into this control.')
  let taken = true
  const stopped = unsent(() => {
    el.focus()
    if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA') {
      // The page's framework watches the element's own setter.
      const own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value')
      own.set.call(el, request.text)
      taken = el.value === request.text
    } else el.textContent = request.text
    if (taken) changed()
  })
  if (!taken) return fail('The field did not take this text. A date is written as YYYY-MM-DD and a time as HH:MM.')
  return stopped ? fail(HELD) : { ok: true }
}

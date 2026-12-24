// Inviting, joining and a phone need a Mercury that runs on a server. Without one, a single line says so.
import {setting,open} from './settings-ui.js'

export const NEEDS_SERVER='For this Mercury has to run on a server.'
export const serverRow=title=>setting(title,NEEDS_SERVER,open('How','hosting'))

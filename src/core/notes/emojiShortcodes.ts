// The GitHub shortcodes that bots and people write most in PRs and comments.
// One not listed here is left as it was written.
const EMOJI: Record<string, string> = {
  '+1': '👍', '-1': '👎', thumbsup: '👍', thumbsdown: '👎',
  white_check_mark: '✅', heavy_check_mark: '✔️', x: '❌', negative_squared_cross_mark: '❎',
  warning: '⚠️', no_entry: '⛔', stop_sign: '🛑', rotating_light: '🚨',
  information_source: 'ℹ️', question: '❓', exclamation: '❗', bulb: '💡',
  link: '🔗', package: '📦', ticket: '🎫', memo: '📝', pencil2: '✏️', pushpin: '📌',
  rocket: '🚀', tada: '🎉', sparkles: '✨', fire: '🔥', zap: '⚡', boom: '💥',
  bug: '🐛', construction: '🚧', wrench: '🔧', hammer: '🔨', gear: '⚙️', recycle: '♻️',
  lock: '🔒', unlock: '🔓', key: '🔑', mag: '🔍', eyes: '👀', books: '📚',
  test_tube: '🧪', whale: '🐳', truck: '🚚', art: '🎨', lipstick: '💄', robot: '🤖',
  hourglass: '⌛', hourglass_flowing_sand: '⏳', calendar: '📅', clock1: '🕐',
  speech_balloon: '💬', chart_with_upwards_trend: '📈', chart_with_downwards_trend: '📉',
  red_circle: '🔴', green_circle: '🟢', yellow_circle: '🟡', large_blue_circle: '🔵',
  white_circle: '⚪', black_circle: '⚫', heavy_plus_sign: '➕', heavy_minus_sign: '➖',
  arrow_right: '➡️', arrow_left: '⬅️', arrow_up: '⬆️', arrow_down: '⬇️',
  star: '⭐', heart: '❤️', smile: '😄', thinking: '🤔', pray: '🙏', clap: '👏',
  ok_hand: '👌', muscle: '💪', wave: '👋', skull: '💀', trophy: '🏆', gift: '🎁',
}

const SHORTCODE = /:([a-z0-9_+-]+):/g

export function emojify(text: string): string {
  return text.replace(SHORTCODE, (match: string, name: string) => EMOJI[name] ?? match)
}

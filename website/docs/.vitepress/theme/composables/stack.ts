// The six isometric plates share a 440 × 250 face and a 38-unit bevel.
export const colors = ['#b429fd', '#6260ff', '#04d88a', '#ff7525', '#1296ff', '#13cfd3']
const marks = [
  'M-21 21V-9H-9V21 M-9 21V-23H7V21 M7 21V-3H21V21 M-26 21H26',
  'M-25 8H25 M-18 19H18 M-14 7A14 14 0 0 1 14 7 M0 -16V-24 M-19 -9L-24 -14 M19 -9L24 -14',
  'M-23 -12L0 -25L23 -12V12L0 25L-23 12Z M-23 -12L0 1L23 -12 M0 1V25',
  'M-12 -15L-27 0L-12 15 M12 -15L27 0L12 15 M6 -23L-6 23',
  'M-24 -12L0 -24L24 -12L0 0Z M-24 0L0 12L24 0 M-24 12L0 24L24 12',
  'M0 -24V24 M-24 0H24'
]

export function stackPainter(ctx: CanvasRenderingContext2D) {
  const front = 'M-220 0 Q-220 7 -207 14 L-20 119 Q0 130 20 119 L207 14 Q220 7 220 0'
  const face = new Path2D(front + ' Q220 -7 207 -14 L20 -119 Q0 -130 -20 -119 L-207 -14 Q-220 -7 -220 0Z')
  const edge = new Path2D(front + ' V38 Q220 45 207 52 L20 157 Q0 168 -20 157 L-207 52 Q-220 45 -220 38Z')
  const icons = marks.map(d => new Path2D(d))
  return (selected: number, levels: number[], dark: boolean, phase: number) => {
    const { width, height } = ctx.canvas
    const ink = dark ? '#e7e6ed' : '#17171c'
    const paper = dark ? '#202025' : '#fafafa'
    const scale = Math.min(width / 460, height / 660)
    ctx.resetTransform()
    ctx.clearRect(0, 0, width, height)
    ctx.setTransform(scale, 0, 0, scale, width / 2, height / 2 - 184 * scale)
    for (let i = levels.length - 1; i >= 0; i--) {
      ctx.save()
      ctx.translate(0, i * 66 - 10 * levels[i])
      const color = colors[i]
      const gradient = ctx.createLinearGradient(-220, 0, 220, 0)
      gradient.addColorStop(0, color)
      gradient.addColorStop(.21, '#ffffff')
      gradient.addColorStop(.36, color)
      gradient.addColorStop(.7, '#10101e')
      gradient.addColorStop(1, color)
      ctx.lineWidth = 1.45
      ctx.strokeStyle = ink
      if (i < selected) {
        ctx.globalAlpha = .42
        ctx.lineWidth = 1.1
        ctx.setLineDash([3, 4])
        ctx.stroke(new Path2D('M-220 0V38 M220 0V38 M-220 38 Q-220 45 -207 52 L-20 157 Q0 168 20 157 L207 52 Q220 45 220 38'))
        ctx.stroke(face)
      } else {
        ctx.fillStyle = paper
        ctx.fill(edge)
        ctx.stroke(edge)
        if (levels[i] > 0) {
          ctx.save()
          ctx.clip(edge)
          ctx.globalAlpha = levels[i]
          ctx.fillStyle = gradient
          ctx.fillRect(-222, 0, 444, 168)
          ctx.globalAlpha *= .45
          ctx.fillStyle = color
          ctx.fillRect(-222, 0, 444, 168)
          ctx.transform(1, 0, -.37, 1, 0, 0)
          ctx.fillStyle = '#fff'
          for (let x = -240; x < 320; x += 2) {
            ctx.globalAlpha = levels[i] * (.04 + .09 * Math.abs(Math.sin(x * 32.4)))
            ctx.fillRect(x, 0, 1, 168)
          }
          ctx.globalAlpha = levels[i] * .36
          ctx.fillRect(-245 + phase * 565, 0, 4, 168)
          ctx.fillRect(-237 + phase * 565, 0, 1, 168)
          ctx.restore()
          ctx.strokeStyle = gradient
        }
        ctx.fillStyle = paper
        ctx.fill(face)
        ctx.stroke(face)
        if (i === selected) {
          ctx.scale(1, .58)
          ctx.rotate(-Math.PI / 4)
          ctx.lineWidth = 7
          ctx.strokeStyle = ink
          ctx.beginPath()
          ctx.arc(0, 0, 44, -.68, .68)
          ctx.moveTo(-34, 28)
          ctx.arc(0, 0, 44, Math.PI - .68, Math.PI + .68)
          ctx.stroke()
          ctx.strokeStyle = color
          ctx.lineJoin = 'round'
          ctx.stroke(icons[i])
        }
      }
      ctx.restore()
    }
  }
}

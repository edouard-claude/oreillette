import { copyFileSync, mkdirSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

for (const pkg of JSON.parse(readFileSync(0, 'utf8')).packages) {
  if (!pkg.source) continue
  const root = dirname(pkg.manifest_path)
  const output = join(process.argv[2], pkg.name + '-' + pkg.version)
  const files = readdirSync(root).filter(name => /^(LICENSE|COPYING|NOTICE)/i.test(name))
  if (!files.length) throw new Error('Missing license for ' + pkg.name)
  mkdirSync(output)
  for (const file of files) copyFileSync(join(root, file), join(output, file))
}

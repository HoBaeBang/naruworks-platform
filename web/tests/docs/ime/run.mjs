import { readFileSync } from 'node:fs';
import { once } from 'node:events';
import { spawn } from 'node:child_process';
import { preview } from 'vite';

const { origin, doc, owner } = JSON.parse(readFileSync(0, 'utf8'));
const server = await preview({
  configFile: false,
  envFile: false,
  logLevel: 'silent',
  preview: {
    host: '127.0.0.1',
    port: 0,
    proxy: { '/api': { target: origin, ws: true } },
  },
});
try {
  const linux = process.platform === 'linux';
  const shots = process.env.DOCS_IME_SHOTS;
  const child = spawn(
    'docker',
    [
      'run',
      '--rm',
      '-i',
      '--shm-size=512m',
      ...(shots ? ['-v', shots + ':/shots'] : []),
      ...(linux ? ['--network=host'] : []),
      '-v',
      process.cwd() + '/node_modules:/work/node_modules:ro',
      '-v',
      process.cwd() + '/tests/docs/ime:/work/ime:ro',
      process.env.DOCS_IME_IMAGE || 'naru-docs-ime:local',
      'sh',
      'ime/start.sh',
    ],
    { stdio: ['pipe', 'inherit', 'inherit'] },
  );
  const result = once(child, 'close');
  child.stdin.end(
    JSON.stringify({
      doc,
      owner,
      port: server.httpServer.address().port,
      linux,
      shots: Boolean(shots),
    }),
  );
  const [code] = await result;
  if (code !== 0) throw Error('입력기 검사 실패');
} finally {
  await server.close();
}

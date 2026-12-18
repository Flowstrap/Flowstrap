import { test } from 'node:test';
import assert from 'node:assert/strict';
import release, { selectRelease } from '../api/release.js';

const page = 'https://github.com/Flowstrap/Flowstrap/releases';
const tag = 'v1.2.3';
const name = 'Flowstrap_1.2.3_x64-setup.exe';
const url = `${page}/download/${tag}/${name}`;
const published = '2026-11-04T03:28:11Z';
const sha256 = 'a4'.repeat(32);
const asset = { name, size:23456432, state:'uploaded', browser_download_url:url, digest:`sha256:${sha256}` };
const fixture = { tag_name:tag, published_at:published, assets:[{name:'other'}, asset] };

test('select the x64 installer and the GitHub digest, never an arbitrary attachment', () => {
  assert.deepEqual(selectRelease(fixture), {status:'ready', tag, published, page:`${page}/tag/${tag}`, name, url, bytes:asset.size, sha256});
  for (const digest of [undefined,'not-a-hash','sha256:1234']) {
    assert.equal(selectRelease({...fixture,assets:[{...asset,digest}]}).sha256,null);
  }
});

test('ignore drafts, prereleases and unsupported releases', () => {
  for (const key of ['draft','prerelease']) assert.equal(selectRelease({...fixture,[key]:true}).status, 'unpublished');
  for (const bad of [
    { name: 'Flowstrap_1.2.3_arm64-setup.exe' }, {size:0}, {state:'starter'},
    { browser_download_url:url.replace('github.com','example.org') },
    { browser_download_url:url.replace('/Flowstrap/','/Another/') },
    { browser_download_url:url.replace(tag,'v2') }, { browser_download_url:url+'?query' },
  ]) assert.equal(selectRelease({...fixture,assets:[{...asset,...bad}]}).status, 'missing');
  assert.equal(selectRelease({...fixture,assets:[]}).status,'missing');
  assert.throws(()=>selectRelease({...fixture,tag_name:'../escape'}));
});

const run = async (t, status, body, method='GET') => {
  const mocked=t.mock.method(globalThis,'fetch',async url=>{
    assert.equal(url,'https://api.github.com/repos/Flowstrap/Flowstrap/releases/latest');
    if (!status) throw Error('offline');
    return Response.json(body,{status});
  });
  const res={statusCode:200,headers:{},setHeader(name,value){this.headers[name]=value},end(data){this.body=data && JSON.parse(data)}};
  await release({method},res);
  res.calls=mocked.mock.callCount();
  mocked.mock.restore();
  return res;
};

test('no release is distinct from outages or rate limits; cache only valid responses',async t=>{
  for (const [status,body,expected] of [[404,{},'unpublished'],[200,fixture,'ready'],[200,{...fixture,assets:[]},'missing']]) {
    const result=await run(t,status,body);
    assert.equal(result.body.status,expected);
    assert.equal(result.headers['Vercel-CDN-Cache-Control'],'public, s-maxage=300');
  }
  for (const status of [0,403,429,503,200]) {
    const result=await run(t,status,{message:'upstream failure'});
    assert.equal(result.statusCode,502);
    assert.deepEqual(result.body,{status:'error'});
    assert.equal(result.headers['Cache-Control'],'no-store');
  }
});

test('allow only GET and HEAD',async t=>{
  const head=await run(t,200,fixture,'HEAD');
  assert.equal(head.body,undefined);
  const post=await run(t,200,fixture,'POST');
  assert.equal(post.statusCode,405);
  assert.equal(post.calls,0);
});

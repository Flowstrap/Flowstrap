import test from 'node:test';
import assert from 'node:assert/strict';
import { readSupporters } from '../api/supporters.js';

const env = { AFDIAN_USER_ID: 'test', AFDIAN_TOKEN: 'fixture', AFDIAN_HIDDEN_IDS: 'skip' };
test('missing credentials and an empty sponsor list are distinct', async () => {
  assert.deepEqual(await readSupporters({}), {status:'unconfigured', names:[], supporters:[]});
  assert.deepEqual(await readSupporters(env, async () =>
    Response.json({ec:200,data:{total_page:0,total_count:0,list:null}})), {status:'ready', names:[], supporters:[]});
});
test('paginate, return public display names, and attach verified Roblox avatars first', async () => {
  let count = 0;
  const result = await readSupporters(env, async (url, options) => {
    assert.equal(url,'https://afdian.com/api/open/query-sponsor');
    assert.equal(JSON.parse(JSON.parse(options.body).params).page, ++count);
    const list = [
      {user:{user_id:'1', name:'小明', avatar:'private'}, all_sum_amount:'123'},
      {user:{user_id:'skip',name:'Hidden'}},
      {user:{user_id:'2',name:'Anon'},is_anonymous:1},
    ];
    if (count === 2) list.push({user:{user_id:'3',name:'xiaoph'},is_anonymous:'0'});
    return Response.json({ec:200,data:{total_page:2,list}});
  });
  assert.equal(count,2);
  assert.deepEqual(result,{
    status:'ready',
    names:['xiaoph','小明'],
    supporters:[
      {
        name:'xiaoph',
        robloxUsername:'xiaopppphao',
        robloxUserId:4676750029,
        avatarUrl:'https://flowstrap.app/supporters/4676750029.png',
      },
      { name:'小明' },
    ],
  });
});
test('API errors are not empty lists', async () => {
  await assert.rejects(readSupporters(env,async () => Response.json({ec:400})));
});

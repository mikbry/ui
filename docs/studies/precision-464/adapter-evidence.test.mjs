import assert from 'node:assert/strict';
import test from 'node:test';
import { classifyAdapter, requireAppleMetal } from './adapter-evidence.mjs';

const apple = { vendor:'apple', architecture:'metal-3', device:'', description:'', isFallbackAdapter:false };
const metal = { devices:[{vendorId:0x106b,deviceString:'Apple GPU'}], auxAttributes:{glRenderer:'ANGLE (Apple, Apple GPU, Metal)'} };

test('requires independent WebGPU identity and browser Metal diagnostics', () => {
  assert.equal(requireAppleMetal(apple,metal).classification,'apple-metal-hardware');
  for (const [adapter,gpu] of [
    [{...apple,isFallbackAdapter:true},metal],
    [{...apple,isFallbackAdapter:undefined},metal],
    [{...apple,vendor:''},metal],
    [{...apple,architecture:''},metal],
    [{...apple,architecture:'apple'},metal],
    [{...apple,vendor:'google',architecture:'swiftshader'},metal],
    [apple,undefined],
    [apple,{...metal,devices:[]}],
    [apple,{...metal,auxAttributes:{glRenderer:'ANGLE OpenGL'}}],
    [apple,{...metal,auxAttributes:{glRenderer:'ANGLE Metal SwiftShader'}}],
  ]) assert.throws(()=>requireAppleMetal(adapter,gpu),/Apple Metal hardware required/);
});

test('software remains explicitly labeled when hardware acceptance is not requested', () => {
  assert.equal(classifyAdapter({vendor:'google',architecture:'swiftshader',isFallbackAdapter:true},metal).classification,'software');
  assert.equal(classifyAdapter({vendor:'apple'},undefined).classification,'unverified');
});

cd /home/user/quickjs-guest; SP=/tmp/claude-0/s/021888396211/scratchpad; out=$SP/mainrounds.jsonl; : > $out
for r in 1 2 3; do
 for v in base fused; do node $SP/mainbench.mjs $SP/main-$v-c.wasm 2 engine/bench/programs-main engine/bench/programs-main-fn | sed "s/^{/{\"v\":\"$v\",/" >> $out; done
 node $SP/mainbench.mjs $SP/main-base-c.wasm 2 $SP/q $SP/q-fn | sed 's/^{/{"v":"qjs",/' >> $out
done; echo done >> $out

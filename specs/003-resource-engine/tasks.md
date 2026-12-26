# Tasks & observed acceptance
|Task|Observable acceptance|
|---|---|
|Classify eligibility|unknown/audio/pinned/visible/pending/idle false negatives protect, tests in resource.rs|
|Close/reopen|owned controller Close succeeds; selected discarded reader re-renders same content in a fresh controller; late keys ignored|
|Resume|same generation + affirmative Resume + SDK readback prior to Active; new navigation invalidates the logical sleep without orphaning an in-flight call|
|Durable clear|refused primary replacement is not reported as durable; last valid primary unchanged; success survives restart|
|Metrics|bounded off-STA native worker, missing metrics unavailable, PID creation identity checks|
|Evidence|raw schema audited and aggregated by arm; do not promote hosted data to physical or insufficient savings to PASS|

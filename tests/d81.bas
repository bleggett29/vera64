10 rem 1581: format, write, read back, scratch, validate
20 open 15,8,15,"n0:vera81,81":input#15,a,b$,c,d:print a;b$;c;d
30 open 2,8,2,"0:log,s,w":for i=1 to 60:print#2,"line";i;i*i:next:close 2
40 input#15,a,b$,c,d:print a;b$;c;d
50 open 2,8,2,"0:log,s,r":for i=1 to 60:input#2,a$:next:close 2:print a$
60 save "0:self",8
70 print#15,"s0:log":input#15,a,b$,c,d:print a;b$;c;d
80 print#15,"v0":input#15,a,b$,c,d:print a;b$;c;d
90 close 15:print "done"

#include <assert.h>
#include "../driver/decode.h"
int main(void) {
    const unsigned int registers[] = {
        0x43e, 0x44f, 0x464, 0x465, 0x46c, 0x46d, 0x727, 0x74e, 0x751, 0x765, 0x766, 0x767, 0x768, 0x769, 0x76a, 0x76b, 0x78c,
        0x75b, 0x75c, 0x783, 0x784, 0x785, 0x78e, 0x7ab, 0x7b9, 0x7c5, 0x7c6, 0x1801, 0x1802, 0x1803, 0x1805, 0x1808
    };
    for (unsigned int n=0; n<=0xffff; n++) {
        int expected = n >= 0xf00 && n < 0xf60;
        for (unsigned int i=0; i<sizeof(registers)/sizeof(registers[0]); i++)
            expected |= n == registers[i];
        assert(jl_readable_register(n) == expected);
        assert(jl_valid_ec_byte(n) == (n<0xff && n!=0xe5));
    }
    assert(!jl_readable_register(0x1043e));
    assert(!jl_valid_ec_byte(~0ULL));
    for (int n=0;n<=65535;n++)
        assert(jl_rpm(n>>8,n&255,n>>8)==(n<=12000?n:-1));
    assert(jl_rpm(1,2,2)==-1 && jl_rpm(-1,2,-1)==-1);
    assert(jl_rpm(1,-1,1)==-1 && jl_rpm(0,256,0)==-1);
    for (int n=-1;n<=256;n++) {
        int v=n&127;
        assert(jl_limit(n)==(n>=0 && n<=255 && v>=1 && v<=99?v:-1));
    }
    assert(jl_mode(0,128)==0 && jl_mode(0,0)==1 && jl_mode(0,16)==2);
    assert(jl_mode(64,144)==3 && jl_mode(0,144)==-1);
    assert(jl_mode(255,0)==-1 && jl_mode(0,-1)==-1);
    for (int n=-1;n<=256;n++) {
        for (unsigned int mode=0;mode<3;mode++) {
            const int bits[]={0x80,0,0x10};
            int target=(n&~0x90)|bits[mode];
            int valid=jl_valid_ec_byte(n) && (n&0x90)!=0x90 && jl_valid_ec_byte(target);
            assert(jl_mode_target(0,n,mode)==(valid?target:-1));
            if (valid) {
                assert(jl_mode(0,target)==(int)mode);
                assert((target&~0x90)==(n&~0x90));
            }
            assert(jl_mode_target(0x40,n,mode)==-1);
        }
    }
    for (int flags=-1; flags<=256; flags++) {
        for (unsigned int state=0; state<=2; state++) {
            int target=(flags & ~0x10) | (state == 1 ? 0x10 : 0);
            int good=state<=1 && jl_valid_ec_byte(flags) && jl_valid_ec_byte(target);
            assert(jl_fn_lock_target(flags,state)==(good ? target : -1));
        }
    }
    for (int flags=-1; flags<=256; flags++) {
        int good=flags>=0 && flags<=0x9f && !(flags&2);
        assert(jl_kbd_level(flags)==(good?flags>>5:-1));
        for (unsigned int level=0;level<=5;level++) {
            int target=jl_kbd_target(flags,level);
            assert(target==(good && level<=4?((flags&15)|(level<<5)|16):-1));
        }
    }
    for (int level=1;level<=4;level++)
        for (int channel=0;channel<=50;channel++)
            assert(jl_rgb_channel(channel*level,level)==channel);
    assert(jl_rgb_channel(3,2)==-1 && jl_rgb_channel(201,4)==-1);
    assert(jl_rgb_channel(0,0)==-1);
    assert(jl_mode_target(0,0,3)==-1);
    assert(jl_mode_target(0xe5,0,1)==-1);
}
